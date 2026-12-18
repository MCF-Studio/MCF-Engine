//! Le soleil vu par la caméra (consigne C-2026-12-15-N4, point 3) : disque atténué, éblouissement et halo, voile
//! de jour pour les rayons à travers le feuillage.
//!
//! Constat (lu dans `bevy_pbr/src/atmosphere/functions.wesl`, `sample_sun_radiance`) : le ciel de Bevy dessine le
//! disque à la luminance physique, éclairement / angle solide. Soleil à 130 klx, `SunDisk::EARTH`
//! (6,8e-5 sr) : ≈ 1,9e9 cd/m². Avec `Exposure::SUNLIGHT` (EV100 15), la valeur affichée vaut ≈ 48 000 : un rond
//! blanc et dur, et un halo (bloom) qui blanchirait tout l'écran. Ce module :
//! - [`intensite_disque`] : `SunDisk::intensity` qui ramène le disque, après exposition, à [`LUMINANCE_DISQUE`]
//!   (toujours très au-dessus du blanc du tonemapping : cœur blanc, énergie bornée pour le halo) ;
//! - [`force_halo`] : intensité du bloom, plus forte quand la caméra regarde le soleil (éblouissement) ;
//! - [`facteur_voile`] : un voile d'air humide de jour, près du sol, pour que la brume volumétrique montre les
//!   rayons du soleil entre les feuilles même à midi (la brume du matin, elle, se dissipe après le lever).
//!
//! Avec la feature `rendu` : [`HaloSoleil`] (caméra), [`VoileDeJour`] (boîte de brume) ; le disque est réglé sur
//! chaque lumière [`crate::qualite::SoleilAmbiance`] qui porte un `SunDisk`. Ce module n'écrit ni l'exposition ni
//! le tonemapping ni la couleur du soleil (cycle jour / nuit : `cycle::lumiere`, `cycle::rendu`).

use bevy::math::ops;
use bevy::prelude::*;

/// Luminance du disque après exposition (valeur linéaire affichée avant tonemapping). Le blanc d'ACES est atteint
/// vers 10 à 16 : le cœur reste blanc, le bloom en tire un halo sans blanchir l'écran.
pub const LUMINANCE_DISQUE: f32 = 40.0;

/// Intensité du bloom quand le soleil est dans le dos ou couché (lumières vives, reflets).
pub const HALO_BASE: f32 = 0.05;
/// Intensité ajoutée au bloom quand la caméra regarde le soleil en face, soleil levé.
/// 0,10 jusqu'au 2026-12-15 : ciel blanc face au soleil levant (7 h).
pub const HALO_ECLAT: f32 = 0.06;
/// Demi-angle (°) du cône d'éblouissement : au-delà de cet écart entre le regard et le soleil, pas d'éclat ajouté.
pub const CONE_ECLAT_DEG: f32 = 35.0;

/// `SunDisk::intensity` pour que le disque vaille [`LUMINANCE_DISQUE`] après exposition. `eclairement_lux` :
/// éclairement du soleil (`DirectionalLight::illuminance`) ; `ev100` : exposition de la caméra ;
/// `taille_angulaire` : `SunDisk::angular_size` (rad). Résultat dans [0, 1] (1 = luminance physique de Bevy).
/// Entrées non finies ou nulles : 1 (rien de changé).
pub fn intensite_disque(eclairement_lux: f32, ev100: f32, taille_angulaire: f32) -> f32 {
    if !(eclairement_lux.is_finite()
        && ev100.is_finite()
        && taille_angulaire.is_finite()
        && eclairement_lux > 0.0
        && taille_angulaire > 0.0)
    {
        return 1.0;
    }
    // Angle solide du disque, même formule que Bevy (petit angle).
    let angle_solide = taille_angulaire * taille_angulaire * 0.25 * core::f32::consts::PI;
    let luminance = eclairement_lux / angle_solide;
    // Exposition de Bevy (`Exposure::exposure`) : 2^-EV100 / 1,2.
    let exposition = ops::exp2(-ev100) / 1.2;
    let affichee = luminance * exposition;
    if affichee.is_finite() && affichee > 0.0 {
        (LUMINANCE_DISQUE / affichee).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// Hauteur (°) du soleil au-dessus de l'horizon pour une lumière directionnelle qui éclaire vers `direction`
/// (son −Z local). Entrée nulle ou non finie : 0.
pub fn hauteur_soleil_deg(direction: Vec3) -> f32 {
    let vers_soleil = -direction.normalize_or_zero();
    if vers_soleil == Vec3::ZERO || !vers_soleil.is_finite() {
        return 0.0;
    }
    ops::asin(vers_soleil.y.clamp(-1.0, 1.0)).to_degrees()
}

/// Part visible du soleil selon sa hauteur (°) : 0 sous −1°, 1 au-dessus de 3° (le disque passe l'horizon).
pub fn visibilite_soleil(hauteur_deg: f32) -> f32 {
    transition(-1.0, 3.0, finie_ou(hauteur_deg, -90.0))
}

/// Intensité du bloom (`Bloom::intensity`) : [`HALO_BASE`], plus [`HALO_ECLAT`] quand `regard` (direction de la
/// caméra) entre dans le cône de [`CONE_ECLAT_DEG`] autour de `vers_soleil`, multiplié par `visibilite`
/// ([`visibilite_soleil`]). Entrées nulles ou non finies : [`HALO_BASE`].
pub fn force_halo(regard: Vec3, vers_soleil: Vec3, visibilite: f32) -> f32 {
    let (r, s) = (regard.normalize_or_zero(), vers_soleil.normalize_or_zero());
    if r == Vec3::ZERO || s == Vec3::ZERO || !(r.is_finite() && s.is_finite()) {
        return HALO_BASE;
    }
    let bord = ops::cos(CONE_ECLAT_DEG.to_radians());
    let face = transition(bord, 1.0, r.dot(s));
    // Carré : l'éclat monte vite seulement près du disque.
    HALO_BASE + HALO_ECLAT * face * face * finie_ou(visibilite, 0.0).clamp(0.0, 1.0)
}

/// Facteur du voile de jour dans [0, 1] selon la hauteur du soleil (°) : 0 sous 0° (sans soleil, la brume ne fait
/// qu'absorber : piège 2 de [`crate::brume`]), plein au-dessus de 8°.
pub fn facteur_voile(hauteur_deg: f32) -> f32 {
    transition(0.0, 8.0, finie_ou(hauteur_deg, -90.0))
}

fn finie_ou(x: f32, defaut: f32) -> f32 {
    if x.is_finite() { x } else { defaut }
}

/// Transition douce de 0 (`x <= bas`) à 1 (`x >= haut`).
fn transition(bas: f32, haut: f32, x: f32) -> f32 {
    if haut <= bas {
        return if x >= haut { 1.0 } else { 0.0 };
    }
    let t = ((x - bas) / (haut - bas)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(feature = "rendu")]
pub use rendu::{HaloSoleil, VoileDeJour};

#[cfg(feature = "rendu")]
pub(crate) fn construire(app: &mut App) {
    rendu::construire(app);
}

#[cfg(feature = "rendu")]
mod rendu {
    use super::*;
    use crate::brume::compensation_lumiere;
    use crate::qualite::{CameraAmbiance, SoleilAmbiance};
    use bevy::camera::Exposure;
    use bevy::light::{FogVolume, SunDisk};
    use bevy::post_process::bloom::Bloom;
    use bevy::transform::TransformSystems;

    /// Pas des valeurs écrites (1/256) : rien n'est réécrit tant que l'écart reste sous un pas.
    const PAS: f32 = 256.0;

    fn palier(x: f32) -> f32 {
        (x * PAS).round() / PAS
    }

    /// Halo et éblouissement du soleil sur cette caméra : le moteur pose et règle son `Bloom` ([`force_halo`]).
    /// Retirer ce composant laisse le `Bloom` en place (l'application le remplace ou le retire elle-même, par ex.
    /// sous l'eau).
    #[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
    pub struct HaloSoleil;

    /// Voile d'air humide de jour sur cette entité : `volume` est le voile plein (soleil haut). Le moteur pose un
    /// `FogVolume` égal à `volume`, densité × [`facteur_voile`] (hauteur de la 1re lumière [`SoleilAmbiance`]), et
    /// le retire à 0 ou en qualité Bas. Ne pas poser de `FogVolume` soi-même sur cette entité.
    #[derive(Component, Debug, Clone)]
    #[require(Transform, Visibility)]
    pub struct VoileDeJour {
        /// Voile plein.
        pub volume: FogVolume,
        /// `Some(d)` : `light_intensity` recalculée par [`compensation_lumiere`] pour une densité relative `d` de
        /// la texture ; `None` : `light_intensity` de `volume` gardée.
        pub compensation: Option<f32>,
    }

    pub(super) fn construire(app: &mut App) {
        app.add_systems(
            PostUpdate,
            (regler_disque, regler_halo, appliquer_voile).after(TransformSystems::Propagate),
        );
    }

    /// Atténue le disque de chaque soleil [`SoleilAmbiance`] selon l'exposition de la 1re caméra
    /// [`CameraAmbiance`] (sans caméra : rien).
    fn regler_disque(
        cameras: Query<&Exposure, With<CameraAmbiance>>,
        mut soleils: Query<(&DirectionalLight, &mut SunDisk), With<SoleilAmbiance>>,
    ) {
        let Some(exposition) = cameras.iter().next() else {
            return;
        };
        for (lumiere, mut disque) in &mut soleils {
            let voulue = intensite_disque(lumiere.illuminance, exposition.ev100, disque.angular_size);
            // Écart relatif de 1 % au moins (l'intensité vaut ≈ 1e-3 : un pas absolu l'arrondirait à 0).
            if (disque.intensity - voulue).abs() > 0.01 * voulue {
                disque.intensity = voulue;
            }
        }
    }

    /// Pose ou règle le `Bloom` des caméras [`HaloSoleil`] selon leur regard et le 1er soleil [`SoleilAmbiance`].
    fn regler_halo(
        mut commandes: Commands,
        soleils: Query<&GlobalTransform, (With<SoleilAmbiance>, With<DirectionalLight>)>,
        mut cameras: Query<(Entity, &GlobalTransform, Option<&mut Bloom>), With<HaloSoleil>>,
    ) {
        let direction = soleils.iter().next().map(|t| t.forward().as_vec3());
        for (entite, camera, bloom) in &mut cameras {
            let force = palier(match direction {
                Some(d) => force_halo(
                    camera.forward().as_vec3(),
                    -d,
                    visibilite_soleil(hauteur_soleil_deg(d)),
                ),
                None => HALO_BASE,
            });
            match bloom {
                Some(mut b) => {
                    if b.intensity != force {
                        b.intensity = force;
                    }
                }
                None => {
                    commandes.entity(entite).insert(Bloom {
                        intensity: force,
                        ..Bloom::NATURAL
                    });
                }
            }
        }
    }

    fn appliquer_voile(
        mut commandes: Commands,
        qualite: Option<Res<crate::qualite::QualiteAmbiance>>,
        soleils: Query<&GlobalTransform, (With<SoleilAmbiance>, With<DirectionalLight>)>,
        mut voiles: Query<(Entity, &VoileDeJour, &Transform, Option<&mut FogVolume>)>,
    ) {
        let facteur = if qualite.is_some_and(|q| !q.brume()) {
            0.0
        } else {
            soleils.iter().next().map_or(0.0, |t| {
                palier(facteur_voile(hauteur_soleil_deg(t.forward().as_vec3())))
            })
        };
        for (entite, voile, transform, volume) in &mut voiles {
            if facteur <= 0.0 {
                if volume.is_some() {
                    commandes.entity(entite).remove::<FogVolume>();
                }
                continue;
            }
            let mut voulu = voile.volume.clone();
            voulu.density_factor = voile.volume.density_factor * facteur;
            if let Some(d) = voile.compensation {
                voulu.light_intensity = compensation_lumiere(&voulu, transform.scale, d);
            }
            match volume {
                Some(mut v) => {
                    // Seules la densité et la lumière changent ; la dérive garde son décalage.
                    if v.density_factor != voulu.density_factor || v.light_intensity != voulu.light_intensity
                    {
                        v.density_factor = voulu.density_factor;
                        v.light_intensity = voulu.light_intensity;
                    }
                }
                None => {
                    commandes.entity(entite).insert(voulu);
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::qualite::QualiteAmbiance;

        fn appli() -> App {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins);
            construire(&mut app);
            app
        }

        fn soleil(app: &mut App, hauteur_deg: f32) -> Entity {
            let vers = Vec3::new(
                0.0,
                ops::sin(hauteur_deg.to_radians()),
                -ops::cos(hauteur_deg.to_radians()),
            );
            let t = Transform::IDENTITY.looking_to(-vers, Vec3::Y);
            app.world_mut()
                .spawn((
                    SoleilAmbiance,
                    DirectionalLight {
                        illuminance: 130_000.0,
                        ..default()
                    },
                    SunDisk::EARTH,
                    t,
                    GlobalTransform::from(t),
                ))
                .id()
        }

        #[test]
        fn disque_attenue_selon_l_exposition() {
            let mut app = appli();
            let s = soleil(&mut app, 30.0);
            app.world_mut().spawn((CameraAmbiance, Exposure::SUNLIGHT));
            app.update();
            let i = app.world().get::<SunDisk>(s).expect("disque").intensity;
            let attendu = intensite_disque(130_000.0, Exposure::SUNLIGHT.ev100, SunDisk::EARTH.angular_size);
            assert_eq!(i, attendu);
            assert!(i > 0.0 && i < 0.01, "disque atténué : {i}");
        }

        #[test]
        fn halo_pose_puis_plus_fort_face_au_soleil() {
            let mut app = appli();
            soleil(&mut app, 20.0);
            // Caméra qui regarde le nord à 20° de haut : en face du soleil.
            let vers = Vec3::new(0.0, ops::sin(20f32.to_radians()), -ops::cos(20f32.to_radians()));
            let face = Transform::IDENTITY.looking_to(vers, Vec3::Y);
            let dos = Transform::IDENTITY.looking_to(-vers, Vec3::Y);
            let c1 = app
                .world_mut()
                .spawn((HaloSoleil, GlobalTransform::from(face)))
                .id();
            let c2 = app
                .world_mut()
                .spawn((HaloSoleil, GlobalTransform::from(dos)))
                .id();
            app.update();
            let b1 = app.world().get::<Bloom>(c1).expect("bloom posé").intensity;
            let b2 = app.world().get::<Bloom>(c2).expect("bloom posé").intensity;
            assert!(b1 > b2, "face {b1} > dos {b2}");
            assert_eq!(b2, palier(HALO_BASE));
        }

        #[test]
        fn voile_seulement_de_jour_et_en_qualite_haute() {
            let mut app = appli();
            let s = soleil(&mut app, 40.0);
            let v = app
                .world_mut()
                .spawn((
                    VoileDeJour {
                        volume: FogVolume {
                            density_factor: 0.004,
                            ..default()
                        },
                        compensation: Some(0.8),
                    },
                    Transform::from_scale(Vec3::new(400.0, 35.0, 400.0)),
                ))
                .id();
            app.update();
            let d = app
                .world()
                .get::<FogVolume>(v)
                .expect("voile de jour")
                .density_factor;
            assert_eq!(d, 0.004);
            app.world_mut().insert_resource(QualiteAmbiance::Bas);
            app.update();
            assert!(app.world().get::<FogVolume>(v).is_none(), "Bas : aucun FogVolume");
            app.world_mut().insert_resource(QualiteAmbiance::Haut);
            // Soleil couché.
            let nuit = Transform::IDENTITY.looking_to(Vec3::new(0.0, 0.5, -1.0), Vec3::Y);
            app.world_mut()
                .entity_mut(s)
                .insert((nuit, GlobalTransform::from(nuit)));
            app.update();
            assert!(
                app.world().get::<FogVolume>(v).is_none(),
                "nuit : aucun FogVolume"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disque_a_la_luminance_cible() {
        let i = intensite_disque(130_000.0, 15.0, 0.009_308_42);
        // Luminance affichée = éclairement / angle solide × 2^-15 / 1,2 × intensité.
        let angle = 0.009_308_42_f32 * 0.009_308_42 * 0.25 * core::f32::consts::PI;
        let affichee = 130_000.0 / angle * ops::exp2(-15.0) / 1.2 * i;
        assert!((affichee - LUMINANCE_DISQUE).abs() < 0.01, "{affichee}");
        // EV100 plus basse (soir) : image plus claire, donc disque plus atténué pour rester à la cible.
        assert!(intensite_disque(130_000.0, 12.0, 0.009_308_42) < i);
        // Entrées invalides : rien de changé.
        assert_eq!(intensite_disque(f32::NAN, 15.0, 0.01), 1.0);
        assert_eq!(intensite_disque(130_000.0, 15.0, 0.0), 1.0);
        // EV100 très haute : disque sous la cible même sans atténuation, jamais plus que la luminance physique.
        assert_eq!(intensite_disque(130_000.0, 40.0, 0.009_308_42), 1.0);
    }

    #[test]
    fn hauteur_du_soleil() {
        let vers = Vec3::new(0.0, ops::sin(30f32.to_radians()), -ops::cos(30f32.to_radians()));
        assert!((hauteur_soleil_deg(-vers) - 30.0).abs() < 1e-3);
        assert_eq!(hauteur_soleil_deg(Vec3::ZERO), 0.0);
        assert_eq!(visibilite_soleil(-5.0), 0.0);
        assert_eq!(visibilite_soleil(10.0), 1.0);
        assert_eq!(facteur_voile(-1.0), 0.0);
        assert_eq!(facteur_voile(20.0), 1.0);
    }

    #[test]
    fn halo_face_et_dos() {
        let s = Vec3::new(0.0, 0.3, -1.0);
        assert!((force_halo(s, s, 1.0) - (HALO_BASE + HALO_ECLAT)).abs() < 1e-6);
        assert_eq!(force_halo(-s, s, 1.0), HALO_BASE);
        // Soleil couché : pas d'éclat.
        assert_eq!(force_halo(s, s, 0.0), HALO_BASE);
        assert_eq!(force_halo(Vec3::ZERO, s, 1.0), HALO_BASE);
    }
}

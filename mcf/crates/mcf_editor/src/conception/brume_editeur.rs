//! Brume volumétrique de l'éditeur (lot 3e, `mcf/docs/cycle-jour-nuit-jeu.md` § 4).
//!
//! Case « Brume haute qualité » de la section « Heure du jour » (fenêtre Météo), avec le cycle seulement :
//! - [`regler`] tient [`QualiteAmbiance`] à jour (Haut = cycle actif ET case cochée, sinon Bas : réglage par
//!   défaut) et marque la caméra 3D ([`CameraAmbiance`]) et le soleil de l'éditeur ([`SoleilAmbiance`]). Le moteur
//!   (`mcf_ambiance::qualite`) pose et retire la brume de la caméra et les rayons du soleil ;
//! - [`nappe`] pose en Haut une nappe de brume du matin ([`BrumeDuMatin`], texture de vallée qui dérive) de
//!   [`COTE_NAPPE_M`] m autour de la caméra 3D, posée sur le sol (ou sur l'eau) sous la caméra. Elle suit la caméra
//!   par sauts de [`RECENTRAGE_NAPPE_M`] m ; le décalage de la texture compense le saut (même nappe au même endroit
//!   du monde). En Bas, la nappe est retirée.
//!
//! Une seule boîte (pas de grille) : Bevy marche chaque `FogVolume` à part, et une grande boîte s'assombrit
//! (piège 1 de `mcf_ambiance::brume`, compensé). La brume n'est éclairée que dans les cascades du soleil (4 km au
//! plus dans l'éditeur, piège 3) : la nappe y tient.

use bevy::light::FogVolume;
use bevy::prelude::*;
use mcf_ambiance::brume::{self, BrumeDerivante, ProfilBrume};
use mcf_ambiance::cycle::brume_matin::BrumeDuMatin;
use mcf_ambiance::qualite::{CameraAmbiance, QualiteAmbiance, SoleilAmbiance};

use super::Projet;
use super::camera::Vue;
use super::heure::{PanneauHeure, SoleilEditeur};

/// Côté de la nappe (m).
pub const COTE_NAPPE_M: f32 = 800.0;
/// Hauteur de la boîte de la nappe (m) : la densité décroît vers le haut et s'annule au plafond.
pub const HAUTEUR_NAPPE_M: f32 = 40.0;
/// La nappe se recentre quand la caméra s'éloigne de plus de cette distance de son centre (m, à plat).
pub const RECENTRAGE_NAPPE_M: f32 = 150.0;
/// Le bas de la boîte passe sous le sol de cette hauteur (m) : pas de bande claire au ras du terrain.
const ENFOUISSEMENT_M: f32 = 5.0;
/// Densité de la nappe pleine (celle des nappes de vallée de la démo `aube`).
const DENSITE_NAPPE: f32 = 0.012;
/// Dérive de la texture (part de la boîte par seconde) : ≈ 1,2 m/s vers l'est, un peu vers le sud.
const DERIVE_NAPPE: Vec2 = Vec2::new(0.0015, 0.0004);

/// Marque la nappe de brume de l'éditeur.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct NappeEditeur;

/// Réglage voulu : Haut seulement avec le cycle actif et la case cochée.
pub fn qualite_voulue(panneau: &PanneauHeure) -> QualiteAmbiance {
    if panneau.actif && panneau.brume_haute {
        QualiteAmbiance::Haut
    } else {
        QualiteAmbiance::Bas
    }
}

/// Tient [`QualiteAmbiance`] à jour et marque la caméra 3D et le soleil (une fois).
pub fn regler(
    mut commandes: Commands,
    panneau: Res<PanneauHeure>,
    qualite: Option<ResMut<QualiteAmbiance>>,
    cameras: Query<(Entity, &Vue), Without<CameraAmbiance>>,
    soleils: Query<Entity, (With<SoleilEditeur>, Without<SoleilAmbiance>)>,
) {
    let voulue = qualite_voulue(&panneau);
    match qualite {
        Some(mut q) => {
            q.set_if_neq(voulue);
        }
        None => commandes.insert_resource(voulue),
    }
    for (entite, vue) in &cameras {
        if *vue == Vue::Perspective {
            commandes.entity(entite).insert(CameraAmbiance);
        }
    }
    for entite in &soleils {
        commandes.entity(entite).insert(SoleilAmbiance);
    }
}

/// Décalage de texture (part de la boîte, ramené dans [0, 1)) qui garde la nappe au même endroit du monde quand
/// la boîte avance de `saut` (m, à plat) : le shader lit la texture en `uvw + décalage`.
pub fn decalage_apres_saut(decalage: Vec3, saut: Vec2, cote: f32) -> Vec3 {
    if !(saut.is_finite() && cote.is_finite() && cote > 0.0) {
        return decalage;
    }
    Vec3::new(
        (decalage.x + saut.x / cote).rem_euclid(1.0),
        decalage.y,
        (decalage.z + saut.y / cote).rem_euclid(1.0),
    )
}

/// Hauteur du sol (ou de l'eau, si plus haute) sous `point`.
fn sol_sous(projet: &mut Projet, point: Vec2) -> f32 {
    let niveau_eau = projet.carte.manifeste.niveau_eau_m;
    let terrain = &projet.carte.derive().terrain;
    let sol = terrain.hauteur([f64::from(point.x), f64::from(point.y)]);
    let sol = niveau_eau.map_or(sol, |eau| sol.max(eau)) as f32;
    if sol.is_finite() { sol } else { 0.0 }
}

/// Pose, déplace ou retire la nappe selon le réglage et la caméra 3D.
#[allow(clippy::type_complexity)]
pub fn nappe(
    mut commandes: Commands,
    qualite: Option<Res<QualiteAmbiance>>,
    mut projet: ResMut<Projet>,
    mut images: ResMut<Assets<Image>>,
    cameras: Query<(&GlobalTransform, &Vue)>,
    mut nappes: Query<
        (Entity, &mut Transform, &mut BrumeDuMatin, Option<&mut FogVolume>),
        With<NappeEditeur>,
    >,
    mut texture: Local<Option<Handle<Image>>>,
) {
    if !qualite.is_some_and(|q| q.brume()) {
        for (entite, ..) in &nappes {
            commandes.entity(entite).despawn();
        }
        return;
    }
    let Some(oeil) = cameras
        .iter()
        .find(|(_, vue)| **vue == Vue::Perspective)
        .map(|(t, _)| t.translation().xz())
    else {
        return;
    };
    if !oeil.is_finite() {
        return;
    }
    // Lire le terrain dérivé ne modifie pas le projet.
    let projet = projet.bypass_change_detection();
    let hauteur_centre = |sol: f32| sol + 0.5 * HAUTEUR_NAPPE_M - ENFOUISSEMENT_M;
    if let Some((_, mut transform, mut brume, volume)) = nappes.iter_mut().next() {
        let centre = transform.translation.xz();
        if centre.distance(oeil) <= RECENTRAGE_NAPPE_M {
            return;
        }
        let saut = oeil - centre;
        transform.translation = Vec3::new(oeil.x, hauteur_centre(sol_sous(projet, oeil)), oeil.y);
        brume.volume.density_texture_offset =
            decalage_apres_saut(brume.volume.density_texture_offset, saut, COTE_NAPPE_M);
        if let Some(mut v) = volume {
            v.density_texture_offset = decalage_apres_saut(v.density_texture_offset, saut, COTE_NAPPE_M);
        }
        return;
    }
    let texture = texture
        .get_or_insert_with(|| brume::texture_densite(&mut images, &ProfilBrume::vallee()))
        .clone();
    let echelle = Vec3::new(COTE_NAPPE_M, HAUTEUR_NAPPE_M, COTE_NAPPE_M);
    commandes.spawn((
        Name::new("Brume du matin (éditeur)"),
        NappeEditeur,
        Transform {
            translation: Vec3::new(oeil.x, hauteur_centre(sol_sous(projet, oeil)), oeil.y),
            rotation: Quat::IDENTITY,
            scale: echelle,
        },
        BrumeDerivante {
            vitesse: DERIVE_NAPPE,
        },
        BrumeDuMatin {
            // Gouttelettes d'eau : elles diffusent beaucoup, absorbent peu, surtout vers l'avant (contre-jour).
            volume: FogVolume {
                density_factor: DENSITE_NAPPE,
                density_texture: Some(texture),
                absorption: 0.02,
                scattering: 0.30,
                scattering_asymmetry: 0.6,
                ..default()
            },
            // Lumière recalculée par le moteur (piège 1), densité moyenne de la texture.
            compensation: Some(0.5),
        },
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haut_seulement_avec_le_cycle_et_la_case() {
        let mut p = PanneauHeure::default();
        assert_eq!(qualite_voulue(&p), QualiteAmbiance::Bas, "défaut : Bas");
        p.brume_haute = true;
        assert_eq!(qualite_voulue(&p), QualiteAmbiance::Bas, "cycle coupé : Bas");
        p.actif = true;
        assert_eq!(qualite_voulue(&p), QualiteAmbiance::Haut);
        p.brume_haute = false;
        assert_eq!(qualite_voulue(&p), QualiteAmbiance::Bas);
    }

    #[test]
    fn le_saut_garde_la_nappe_en_place() {
        // Point du monde fixe : uvw = (p − centre) / côté + 0,5. Après un saut, uvw + décalage ne change pas.
        let cote = COTE_NAPPE_M;
        let p = Vec2::new(123.0, -47.0);
        let centre = Vec2::new(10.0, 20.0);
        let saut = Vec2::new(170.0, -260.0);
        let avant = Vec3::new(0.3, 0.0, 0.9);
        let apres = decalage_apres_saut(avant, saut, cote);
        let lu = |c: Vec2, d: Vec3| ((p - c) / cote + 0.5 + Vec2::new(d.x, d.z)).rem_euclid(Vec2::ONE);
        let (a, b) = (lu(centre, avant), lu(centre + saut, apres));
        assert!((a - b).length() < 1e-5, "{a} ≠ {b}");
        assert!((0.0..1.0).contains(&apres.x) && (0.0..1.0).contains(&apres.z));
        assert_eq!(decalage_apres_saut(avant, Vec2::NAN, cote), avant);
        assert_eq!(decalage_apres_saut(avant, saut, 0.0), avant);
    }

    #[test]
    fn regler_marque_la_camera_3d_et_le_soleil() {
        let mut app = App::new();
        app.init_resource::<PanneauHeure>().add_systems(Update, regler);
        let camera = app.world_mut().spawn(Vue::Perspective).id();
        let plan = app.world_mut().spawn(Vue::Plan).id();
        let soleil = app.world_mut().spawn(SoleilEditeur).id();
        app.update();
        assert_eq!(*app.world().resource::<QualiteAmbiance>(), QualiteAmbiance::Bas);
        assert!(app.world().get::<CameraAmbiance>(camera).is_some());
        assert!(app.world().get::<CameraAmbiance>(plan).is_none());
        assert!(app.world().get::<SoleilAmbiance>(soleil).is_some());
        {
            let mut p = app.world_mut().resource_mut::<PanneauHeure>();
            p.actif = true;
            p.brume_haute = true;
        }
        app.update();
        assert_eq!(*app.world().resource::<QualiteAmbiance>(), QualiteAmbiance::Haut);
    }
}

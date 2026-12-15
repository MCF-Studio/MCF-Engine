//! Brume volumétrique de l'éditeur (lot 3e, `mcf/docs/cycle-jour-nuit-jeu.md` § 4).
//!
//! Case « Brume haute qualité » de la section « Heure du jour » (fenêtre Météo), avec le cycle seulement :
//! - [`regler`] tient [`QualiteAmbiance`] à jour (Haut = cycle actif ET case cochée, sinon Bas : réglage par
//!   défaut) et marque la caméra 3D ([`CameraAmbiance`]) et le soleil de l'éditeur ([`SoleilAmbiance`]). Le moteur
//!   (`mcf_ambiance::qualite`) pose et retire la brume de la caméra et les rayons du soleil ;
//! - [`nappe`] pose en Haut une nappe de brume du matin ([`BrumeDuMatin`], texture de vallée qui dérive) de
//!   [`COTE_NAPPE_M`] m autour de la caméra 3D, posée sur le sol (ou sur l'eau) sous son centre. Elle suit la
//!   caméra par sauts de [`RECENTRAGE_NAPPE_M`] m ; le décalage de la texture compense le saut (même nappe au même
//!   endroit du monde). La boîte reste **dans les bornes de la carte** ([`boite_dans_carte`]) : pas de brume
//!   au-dessus du vide, hors du bord. En Bas, la nappe est retirée.
//! - Densité ([`densite_nappe`]) : curseur « densité de la brume » du panneau (relative à la nappe de la démo
//!   `aube`) × facteur de la météo ([`facteur_meteo_brume`] : vent, précipitations). L'heure s'y ajoute dans le
//!   moteur ([`BrumeDuMatin`] : formation la nuit, dissipation après le lever).
//!
//! - [`voile`] pose en Haut, de jour, un voile d'air humide ([`VoileDeJour`]) de [`COTE_VOILE_M`] m autour de la
//!   caméra 3D quand elle est à moins de [`HAUTEUR_VOILE_MAX_M`] m du sol : la brume du matin se dissipe après le
//!   lever, le voile garde les rayons du soleil entre les feuilles et les immeubles à toute heure du jour
//!   (C-2026-12-15-N4, point 3). Densité : [`densite_voile`]. Coût : une 2e marche de rayon (à mesurer).
//!
//! La caméra 3D reçoit aussi [`HaloSoleil`] (halo et éblouissement du soleil, bloom réglé par le moteur), en Haut
//! comme en Bas.
//!
//! Une seule boîte (pas de grille) : Bevy marche chaque `FogVolume` à part, et une grande boîte s'assombrit
//! (piège 1 de `mcf_ambiance::brume`, compensé). La brume n'est éclairée que dans les cascades du soleil (4 km au
//! plus dans l'éditeur, piège 3) : la nappe y tient.

use bevy::light::FogVolume;
use bevy::prelude::*;
use mcf_ambiance::brume::{self, BrumeDerivante, ProfilBrume};
use mcf_ambiance::cycle::brume_matin::{BrumeDuMatin, facteur_meteo_brume};
use mcf_ambiance::qualite::{CameraAmbiance, QualiteAmbiance, SoleilAmbiance};
use mcf_ambiance::soleil::{HaloSoleil, VoileDeJour};
use mcf_meteo::EtatMeteo;

use super::Projet;
use super::camera::Vue;
use super::heure::{DENSITE_BRUME_MAX, PanneauHeure, SoleilEditeur};

/// Côté de la nappe (m), réduit à la taille de la carte si elle est plus petite.
pub const COTE_NAPPE_M: f32 = 800.0;
/// Hauteur de la boîte de la nappe (m) : la densité décroît vers le haut et s'annule au plafond.
pub const HAUTEUR_NAPPE_M: f32 = 40.0;
/// La nappe se recentre quand sa place voulue s'éloigne de plus de cette distance de son centre (m, à plat).
pub const RECENTRAGE_NAPPE_M: f32 = 150.0;
/// Le bas de la boîte passe sous le sol de cette hauteur (m) : pas de bande claire au ras du terrain.
const ENFOUISSEMENT_M: f32 = 5.0;
/// Densité de la nappe à la densité relative 1 (celle des nappes de vallée de la démo `aube`).
const DENSITE_NAPPE_REFERENCE: f32 = 0.012;
/// Pas du facteur de la météo (1/64) : pendant une transition, la densité change par petits paliers.
const PAS_METEO: f32 = 64.0;
/// Dérive de la texture (part de la boîte par seconde) : ≈ 1,2 m/s vers l'est, un peu vers le sud.
const DERIVE_NAPPE: Vec2 = Vec2::new(0.0015, 0.0004);

/// Côté du voile de jour (m), réduit à la taille de la carte si elle est plus petite.
pub const COTE_VOILE_M: f32 = 400.0;
/// Hauteur de la boîte du voile (m) : au-dessus des cimes (arbres de 25 à 30 m) et des petits immeubles.
pub const HAUTEUR_VOILE_M: f32 = 45.0;
/// Le voile se recentre quand sa place voulue s'éloigne de plus de cette distance de son centre (m, à plat).
pub const RECENTRAGE_VOILE_M: f32 = 80.0;
/// Au-dessus de cette hauteur de la caméra sur le sol (m), pas de voile : vu d'avion, la boîte se verrait et les
/// rayons sous les arbres ne se voient pas.
pub const HAUTEUR_VOILE_MAX_M: f32 = 120.0;
/// Densité du voile à la densité relative 1 du panneau : air humide léger (≈ 1/3 de la nappe du matin).
const DENSITE_VOILE_REFERENCE: f32 = 0.004;
/// Dérive du voile (part de la boîte par seconde) : ≈ 0,6 m/s, plus lent que la nappe.
const DERIVE_VOILE: Vec2 = Vec2::new(0.0015, 0.0006);

/// Marque la nappe de brume de l'éditeur.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct NappeEditeur;

/// Marque le voile de jour de l'éditeur.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct VoileEditeur;

/// Densité du voile plein (avant le facteur du soleil, appliqué par le moteur) : densité relative du panneau ×
/// facteur de la météo, comme [`densite_nappe`].
pub fn densite_voile(densite_relative: f32, meteo: Option<&EtatMeteo>) -> f32 {
    densite_nappe(densite_relative, meteo) / DENSITE_NAPPE_REFERENCE * DENSITE_VOILE_REFERENCE
}

/// Réglage voulu : Haut seulement avec le cycle actif et la case cochée.
pub fn qualite_voulue(panneau: &PanneauHeure) -> QualiteAmbiance {
    if panneau.actif && panneau.brume_haute {
        QualiteAmbiance::Haut
    } else {
        QualiteAmbiance::Bas
    }
}

/// Densité de la nappe pleine (avant le facteur de l'heure) : densité relative du panneau × facteur de la météo
/// (arrondi au pas de 1/64). Sans météo : air calme. Valeurs non finies : 0.
pub fn densite_nappe(densite_relative: f32, meteo: Option<&EtatMeteo>) -> f32 {
    let relative = if densite_relative.is_finite() {
        densite_relative.clamp(0.0, DENSITE_BRUME_MAX)
    } else {
        0.0
    };
    let facteur = meteo.map_or(1.0, |m| facteur_meteo_brume(m.vent_vitesse, m.precipitations));
    let facteur = (facteur.clamp(0.0, 1.0) * PAS_METEO).round() / PAS_METEO;
    DENSITE_NAPPE_REFERENCE * relative * facteur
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
            commandes.entity(entite).insert((CameraAmbiance, HaloSoleil));
        }
    }
    for entite in &soleils {
        commandes.entity(entite).insert(SoleilAmbiance);
    }
}

/// Place de la nappe dans la carte : `(centre, côtés x et z)`. Côtés au plus [`COTE_NAPPE_M`] (la taille de la
/// carte si elle est plus petite), centre le plus près possible de `oeil` sans que la boîte sorte des bornes
/// `min`..`max` (coins `(x, z)` de la carte). `None` : valeurs non finies ou carte de moins de 1 m.
pub fn boite_dans_carte(oeil: Vec2, min: Vec2, max: Vec2) -> Option<(Vec2, Vec2)> {
    boite_dans_carte_de(oeil, min, max, COTE_NAPPE_M)
}

/// [`boite_dans_carte`] pour une boîte de côté `cote_max` (m).
fn boite_dans_carte_de(oeil: Vec2, min: Vec2, max: Vec2, cote_max: f32) -> Option<(Vec2, Vec2)> {
    if !(oeil.is_finite() && min.is_finite() && max.is_finite()) {
        return None;
    }
    let etendue = max - min;
    if etendue.x < 1.0 || etendue.y < 1.0 {
        return None;
    }
    let cote = etendue.min(Vec2::splat(cote_max));
    let demi = 0.5 * cote;
    Some((oeil.clamp(min + demi, max - demi), cote))
}

/// Décalage de texture (part de la boîte, ramené dans [0, 1)) qui garde la nappe au même endroit du monde quand
/// la boîte avance de `saut` (m, à plat) : le shader lit la texture en `uvw + décalage`. `cote` : côtés x et z.
pub fn decalage_apres_saut(decalage: Vec3, saut: Vec2, cote: Vec2) -> Vec3 {
    if !(saut.is_finite() && cote.is_finite() && cote.x > 0.0 && cote.y > 0.0) {
        return decalage;
    }
    Vec3::new(
        (decalage.x + saut.x / cote.x).rem_euclid(1.0),
        decalage.y,
        (decalage.z + saut.y / cote.y).rem_euclid(1.0),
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

/// Pose, déplace ou retire la nappe selon le réglage, la caméra 3D, la carte, le panneau et la météo.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn nappe(
    mut commandes: Commands,
    qualite: Option<Res<QualiteAmbiance>>,
    panneau: Res<PanneauHeure>,
    meteo: Option<Res<EtatMeteo>>,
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
    // Lire le terrain dérivé ne modifie pas le projet.
    let projet = projet.bypass_change_detection();
    let (a, b) = projet.carte.manifeste.bornes();
    let bornes = (
        Vec2::new(a[0] as f32, a[1] as f32),
        Vec2::new(b[0] as f32, b[1] as f32),
    );
    let Some((cible, cote)) = boite_dans_carte(oeil, bornes.0, bornes.1) else {
        for (entite, ..) in &nappes {
            commandes.entity(entite).despawn();
        }
        return;
    };
    let densite = densite_nappe(panneau.densite_brume, meteo.as_deref());
    let hauteur_centre = |sol: f32| sol + 0.5 * HAUTEUR_NAPPE_M - ENFOUISSEMENT_M;
    if let Some((entite, mut transform, mut brume, volume)) = nappes.iter_mut().next() {
        if (transform.scale.xz() - cote).abs().max_element() > 0.5 {
            // Carte redimensionnée : nouvelle nappe à l'image suivante.
            commandes.entity(entite).despawn();
            return;
        }
        // Le moteur (`BrumeDuMatin`) applique le facteur de l'heure à cette densité pleine.
        if brume.volume.density_factor != densite {
            brume.volume.density_factor = densite;
        }
        let centre = transform.translation.xz();
        if centre.distance(cible) <= RECENTRAGE_NAPPE_M {
            return;
        }
        let saut = cible - centre;
        transform.translation = Vec3::new(cible.x, hauteur_centre(sol_sous(projet, cible)), cible.y);
        brume.volume.density_texture_offset =
            decalage_apres_saut(brume.volume.density_texture_offset, saut, cote);
        if let Some(mut v) = volume {
            v.density_texture_offset = decalage_apres_saut(v.density_texture_offset, saut, cote);
        }
        return;
    }
    let texture = texture
        .get_or_insert_with(|| brume::texture_densite(&mut images, &ProfilBrume::vallee()))
        .clone();
    commandes.spawn((
        Name::new("Brume du matin (éditeur)"),
        NappeEditeur,
        Transform {
            translation: Vec3::new(cible.x, hauteur_centre(sol_sous(projet, cible)), cible.y),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(cote.x, HAUTEUR_NAPPE_M, cote.y),
        },
        BrumeDerivante {
            vitesse: DERIVE_NAPPE,
        },
        BrumeDuMatin {
            // Gouttelettes d'eau : elles diffusent beaucoup, absorbent peu, surtout vers l'avant (contre-jour).
            volume: FogVolume {
                density_factor: densite,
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

/// Pose, déplace ou retire le voile de jour selon le réglage, la caméra 3D (hauteur sur le sol), la carte, le
/// panneau et la météo. Le moteur ([`VoileDeJour`]) applique le facteur du soleil et retire le `FogVolume` la nuit.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn voile(
    mut commandes: Commands,
    qualite: Option<Res<QualiteAmbiance>>,
    panneau: Res<PanneauHeure>,
    meteo: Option<Res<EtatMeteo>>,
    mut projet: ResMut<Projet>,
    mut images: ResMut<Assets<Image>>,
    cameras: Query<(&GlobalTransform, &Vue)>,
    mut voiles: Query<(Entity, &mut Transform, &mut VoileDeJour, Option<&mut FogVolume>), With<VoileEditeur>>,
    mut texture: Local<Option<Handle<Image>>>,
) {
    let oeil = cameras
        .iter()
        .find(|(_, vue)| **vue == Vue::Perspective)
        .map(|(t, _)| t.translation());
    // Lire le terrain dérivé ne modifie pas le projet.
    let projet = projet.bypass_change_detection();
    let place = match oeil {
        _ if !qualite.is_some_and(|q| q.brume()) => None,
        None => return,
        Some(o) if o.y - sol_sous(projet, o.xz()) > HAUTEUR_VOILE_MAX_M => None,
        Some(o) => {
            let (a, b) = projet.carte.manifeste.bornes();
            boite_dans_carte_de(
                o.xz(),
                Vec2::new(a[0] as f32, a[1] as f32),
                Vec2::new(b[0] as f32, b[1] as f32),
                COTE_VOILE_M,
            )
        }
    };
    let Some((cible, cote)) = place else {
        for (entite, ..) in &voiles {
            commandes.entity(entite).despawn();
        }
        return;
    };
    let densite = densite_voile(panneau.densite_brume, meteo.as_deref());
    let hauteur_centre = |sol: f32| sol + 0.5 * HAUTEUR_VOILE_M - ENFOUISSEMENT_M;
    if let Some((entite, mut transform, mut v, volume)) = voiles.iter_mut().next() {
        if (transform.scale.xz() - cote).abs().max_element() > 0.5 {
            commandes.entity(entite).despawn();
            return;
        }
        if v.volume.density_factor != densite {
            v.volume.density_factor = densite;
        }
        let centre = transform.translation.xz();
        if centre.distance(cible) <= RECENTRAGE_VOILE_M {
            return;
        }
        // Même méthode que la nappe : le décalage de la texture garde le voile au même endroit du monde.
        let saut = cible - centre;
        transform.translation = Vec3::new(cible.x, hauteur_centre(sol_sous(projet, cible)), cible.y);
        v.volume.density_texture_offset = decalage_apres_saut(v.volume.density_texture_offset, saut, cote);
        if let Some(mut f) = volume {
            f.density_texture_offset = decalage_apres_saut(f.density_texture_offset, saut, cote);
        }
        return;
    }
    let texture = texture
        .get_or_insert_with(|| brume::texture_densite(&mut images, &ProfilBrume::air_humide()))
        .clone();
    commandes.spawn((
        Name::new("Voile de jour (éditeur)"),
        VoileEditeur,
        Transform {
            translation: Vec3::new(cible.x, hauteur_centre(sol_sous(projet, cible)), cible.y),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(cote.x, HAUTEUR_VOILE_M, cote.y),
        },
        BrumeDerivante {
            vitesse: DERIVE_VOILE,
        },
        VoileDeJour {
            // Air humide : diffuse vers l'avant (rayons en contre-jour), absorbe peu.
            volume: FogVolume {
                density_factor: densite,
                density_texture: Some(texture),
                absorption: 0.02,
                scattering: 0.30,
                scattering_asymmetry: 0.7,
                ..default()
            },
            compensation: Some(0.8),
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
        let cote = Vec2::new(COTE_NAPPE_M, 600.0);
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
        assert_eq!(decalage_apres_saut(avant, saut, Vec2::new(0.0, 1.0)), avant);
    }

    #[test]
    fn la_nappe_reste_dans_la_carte() {
        let (min, max) = (Vec2::splat(-2000.0), Vec2::splat(2000.0));
        // Loin des bords : centrée sur l'œil.
        let (c, cote) = boite_dans_carte(Vec2::new(100.0, -300.0), min, max).expect("boîte");
        assert_eq!(c, Vec2::new(100.0, -300.0));
        assert_eq!(cote, Vec2::splat(COTE_NAPPE_M));
        // Près du bord est et hors de la carte au nord : la boîte touche le bord sans le passer.
        let (c, cote) = boite_dans_carte(Vec2::new(1900.0, -5000.0), min, max).expect("boîte");
        assert_eq!(c, Vec2::new(1600.0, -1600.0));
        assert_eq!((c + 0.5 * cote).x, 2000.0, "bord est");
        assert_eq!((c - 0.5 * cote).y, -2000.0, "bord nord");
        // Carte plus petite que la nappe : la boîte prend toute la carte.
        let (c, cote) =
            boite_dans_carte(Vec2::ZERO, Vec2::new(-300.0, -100.0), Vec2::new(300.0, 100.0)).expect("boîte");
        assert_eq!((c, cote), (Vec2::ZERO, Vec2::new(600.0, 200.0)));
        // Valeurs folles : pas de nappe.
        assert!(boite_dans_carte(Vec2::NAN, min, max).is_none());
        assert!(boite_dans_carte(Vec2::ZERO, min, Vec2::new(f32::INFINITY, 0.0)).is_none());
        assert!(boite_dans_carte(Vec2::ZERO, max, min).is_none());
    }

    #[test]
    fn densite_selon_le_panneau_et_la_meteo() {
        let reference = DENSITE_NAPPE_REFERENCE;
        assert_eq!(densite_nappe(1.0, None), reference);
        assert_eq!(densite_nappe(0.5, None), 0.5 * reference);
        let calme = EtatMeteo {
            vent_vitesse: 1.0,
            precipitations: 0.0,
            ..default()
        };
        assert_eq!(densite_nappe(0.5, Some(&calme)), 0.5 * reference);
        let tempete = EtatMeteo {
            vent_vitesse: 25.0,
            precipitations: 1.0,
            ..default()
        };
        assert_eq!(densite_nappe(1.0, Some(&tempete)), 0.0);
        // Préréglage Clair (météo par défaut, vent 5 m/s) : ≈ 80 % de la densité du curseur.
        let clair = densite_nappe(1.0, Some(&EtatMeteo::default())) / reference;
        assert!(clair > 0.75 && clair < 0.85, "{clair}");
        assert_eq!(densite_nappe(f32::NAN, None), 0.0);
        assert_eq!(densite_nappe(99.0, None), DENSITE_BRUME_MAX * reference);
    }

    #[test]
    fn voile_plus_leger_que_la_nappe() {
        assert_eq!(densite_voile(1.0, None), DENSITE_VOILE_REFERENCE);
        assert!(densite_voile(1.0, None) < densite_nappe(1.0, None));
        assert_eq!(densite_voile(f32::NAN, None), 0.0);
        let (_, cote) = boite_dans_carte_de(
            Vec2::ZERO,
            Vec2::splat(-2000.0),
            Vec2::splat(2000.0),
            COTE_VOILE_M,
        )
        .expect("boîte");
        assert_eq!(cote, Vec2::splat(COTE_VOILE_M));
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
        assert!(app.world().get::<HaloSoleil>(camera).is_some());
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

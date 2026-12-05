//! Rendu des éclairs (chantier « ciel d'orage ») : à chaque message [`Eclair`] de l'[`Orage`],
//! * un flash dans les nuages : la marche des nuages ajoute la lumière de l'éclair autour de son point d'origine
//!   ([`FlashEclair`], lu par `nuages`), ce qui éclaire le ciel ;
//! * une lumière ponctuelle sans ombre au même endroit, qui éclaire la scène (mer, navires, sol) le temps du flash ;
//! * pour les éclairs qui touchent le sol, un trait de foudre ramifié (ruban toujours face à la caméra au moment
//!   de l'éclair, additif, non éclairé), visible pendant chaque coup de foudre.
//!
//! L'intensité suit [`Orage::eclat`] (plusieurs coups dans le même canal). Rien n'est dessiné entre deux éclairs :
//! la lumière et le trait sont cachés. Un seul éclair à la fois ; maillage du trait borné (≈ 170 points, ≈ 650
//! triangles), reconstruit seulement quand un éclair tombe. La forme ne dépend que de [`Eclair::graine`].

use bevy::asset::RenderAssetUsages;
use bevy::camera::Exposure;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::math::ops;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::bruit::hash;
use crate::orage::{Eclair, Orage};

/// Réglages du rendu des éclairs (la fréquence et l'activation sont dans [`Orage`]).
#[derive(Resource, Reflect, Debug, Clone, PartialEq)]
#[reflect(Resource, Default)]
pub struct ReglagesEclairs {
    /// Trait de foudre visible pour les éclairs qui touchent le sol.
    pub trait_visible: bool,
    /// Lumière ponctuelle qui éclaire la scène pendant le flash.
    pub lumiere_scene: bool,
    /// Éclairement reçu par la caméra au pic du flash d'un éclair tout proche (250 m), en part de l'éclairement
    /// de référence de l'exposition de la caméra (voir [`eclairement_reference`]) ; 15 % de cette valeur pour le
    /// plus lointain (3,5 km). Relatif à l'exposition : le flash se voit autant de jour que de nuit.
    pub eclairement_relatif: f32,
    /// Éclairement au cœur du flash dans les nuages, en part de l'éclairement de référence ; décroît sur
    /// environ 900 m.
    pub nuages_relatif: f32,
}

impl Default for ReglagesEclairs {
    fn default() -> Self {
        Self {
            trait_visible: true,
            lumiere_scene: true,
            eclairement_relatif: 1.0,
            nuages_relatif: 40.0,
        }
    }
}

/// Flash en cours, lu par la marche des nuages (éclairement nul hors flash).
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct FlashEclair {
    /// Point d'origine de la lumière (dans les nuages), en mètres.
    pub position: Vec3,
    /// Éclairement au cœur du flash (lux).
    pub eclairement_lux: f32,
}

/// Lumière ponctuelle du flash.
#[derive(Component)]
pub struct LumiereEclair;

/// Maillage du trait de foudre.
#[derive(Component)]
pub struct TraitFoudre;

#[derive(Resource, Default)]
pub(crate) struct EclairEnCours {
    actif: bool,
    /// Origine du flash dans les nuages.
    origine: Vec3,
    proximite: f32,
    au_sol: bool,
}

#[derive(Resource)]
struct MaillageTrait(Handle<Mesh>);

/// Lumière, flash des nuages et trait de foudre. Ajouté par `McfNuagesPlugin` ; peut aussi l'être à la main (ne
/// s'installe qu'une fois). Nécessite `McfMeteoPlugin` (qui tire les éclairs).
pub struct McfEclairsPlugin;

impl Plugin for McfEclairsPlugin {
    fn build(&self, app: &mut App) {
        #[derive(Resource)]
        struct EclairsInstalles;
        if app.world().contains_resource::<EclairsInstalles>() {
            return;
        }
        app.insert_resource(EclairsInstalles)
            .register_type::<ReglagesEclairs>()
            .init_resource::<ReglagesEclairs>()
            .init_resource::<FlashEclair>()
            .init_resource::<EclairEnCours>()
            .add_systems(Startup, creer)
            .add_systems(
                Update,
                (declencher, animer_eclairs).chain().after(crate::MiseAJourMeteo),
            );
    }

    fn is_unique(&self) -> bool {
        false
    }
}

fn creer(
    mut commandes: Commands,
    maillages: Option<ResMut<Assets<Mesh>>>,
    materiaux: Option<ResMut<Assets<StandardMaterial>>>,
) {
    commandes.spawn((
        LumiereEclair,
        PointLight {
            color: Color::linear_rgb(0.8, 0.86, 1.0),
            intensity: 0.0,
            range: 1000.0,
            ..default()
        },
        Transform::default(),
        Visibility::Hidden,
    ));
    // Sans maillages ni matériaux (application sans rendu PBR) : flash seul, pas de trait.
    let (Some(mut maillages), Some(mut materiaux)) = (maillages, materiaux) else {
        return;
    };
    let mut maillage = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    remplir_maillage(&mut maillage, &TraitCalcule::default());
    let maillage = maillages.add(maillage);
    let materiau = materiaux.add(StandardMaterial {
        base_color: Color::linear_rgb(7.0, 7.5, 9.0),
        unlit: true,
        alpha_mode: AlphaMode::Add,
        fog_enabled: false,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    commandes.spawn((
        TraitFoudre,
        Mesh3d(maillage.clone()),
        MeshMaterial3d(materiau),
        // Toujours visible, éteint par une échelle nulle : un trait masqué par `Visibility` ne serait dessiné
        // qu'une fois son pipeline compilé, plusieurs images après sa première apparition (le premier éclair,
        // qui dure 0,1 s, n'aurait jamais de trait).
        Transform::from_scale(Vec3::ZERO),
        Visibility::Visible,
        NotShadowCaster,
        // Le maillage change à chaque éclair : sa boîte englobante ne serait pas recalculée.
        NoFrustumCulling,
    ));
    commandes.insert_resource(MaillageTrait(maillage));
}

#[allow(clippy::too_many_arguments)]
fn declencher(
    mut eclairs: MessageReader<Eclair>,
    reglages: Res<ReglagesEclairs>,
    reglages_nuages: Option<Res<crate::nuages::ReglagesNuages>>,
    cameras: Query<(&GlobalTransform, Has<crate::CameraMeteo>), With<Camera3d>>,
    maillage: Option<Res<MaillageTrait>>,
    maillages: Option<ResMut<Assets<Mesh>>>,
    mut en_cours: ResMut<EclairEnCours>,
    mut traits: Query<&mut Transform, With<TraitFoudre>>,
) {
    let Some(e) = eclairs.read().last().copied() else {
        return;
    };
    let centre = crate::centre_meteo(&cameras);
    let base = reglages_nuages.map_or(1500.0, |r| r.bas.max(200.0));
    let sol = Vec3::new(centre.x, 0.0, centre.z) + e.direction() * e.distance_m;
    let h = hash(e.graine ^ 0x5bd1_e995);
    let au_dessus = if e.au_sol {
        250.0
    } else {
        600.0 + (h & 0x3ff) as f32 * 0.8
    };
    *en_cours = EclairEnCours {
        actif: true,
        origine: sol + Vec3::Y * (base + au_dessus),
        proximite: e.proximite,
        au_sol: e.au_sol,
    };
    if !(e.au_sol && reglages.trait_visible) {
        return;
    }
    let vers_camera = Vec3::new(centre.x - sol.x, 0.0, centre.z - sol.z).normalize_or(Vec3::Z);
    // Demi-largeur ≈ 0,0035 rad vu de la caméra : 3 à 4 px de large en 1080p, visible sans paraître épais.
    let trait_calcule = calculer_trait(e.graine, base, (e.distance_m * 0.0035).max(1.5), vers_camera);
    if let Some(m) = maillage
        && let Some(mut maillages) = maillages
        && let Some(mut m) = maillages.get_mut(&m.0)
    {
        remplir_maillage(&mut m, &trait_calcule);
    }
    for mut t in &mut traits {
        t.translation = sol;
    }
}

/// Système qui suit le flash ; les nuages lisent [`FlashEclair`] après lui.
#[allow(clippy::type_complexity)]
pub(crate) fn animer_eclairs(
    orage: Res<Orage>,
    reglages: Res<ReglagesEclairs>,
    mut en_cours: ResMut<EclairEnCours>,
    mut flash: ResMut<FlashEclair>,
    cameras: Query<(&GlobalTransform, Has<crate::CameraMeteo>), With<Camera3d>>,
    expositions: Query<(Option<&Exposure>, Has<crate::CameraMeteo>), With<Camera3d>>,
    mut lumieres: Query<(&mut PointLight, &mut Transform, &mut Visibility), With<LumiereEclair>>,
    mut traits: Query<&mut Transform, (With<TraitFoudre>, Without<LumiereEclair>)>,
) {
    let eclat = orage.eclat();
    let cacher = |v: &mut Mut<Visibility>| {
        if **v != Visibility::Hidden {
            **v = Visibility::Hidden;
        }
    };
    let echelle_trait = |t: &mut Mut<Transform>, visible: bool| {
        let e = if visible { Vec3::ONE } else { Vec3::ZERO };
        if t.scale != e {
            t.scale = e;
        }
    };
    if !en_cours.actif || eclat <= 0.0 {
        if flash.eclairement_lux != 0.0 {
            flash.eclairement_lux = 0.0;
        }
        for (_, _, mut v) in &mut lumieres {
            cacher(&mut v);
        }
        for mut t in &mut traits {
            echelle_trait(&mut t, false);
        }
        if en_cours.actif && orage.depuis_eclair() >= 1.0 {
            en_cours.actif = false;
        }
        return;
    }
    // Exposition de la caméra météo (à défaut, de la première caméra 3D).
    let ev100 = expositions
        .iter()
        .max_by_key(|(_, meteo)| *meteo)
        .map_or(Exposure::default().ev100, |(e, _)| {
            e.copied().unwrap_or_default().ev100
        });
    let reference = eclairement_reference(ev100);
    *flash = FlashEclair {
        position: en_cours.origine,
        eclairement_lux: eclat * reglages.nuages_relatif.max(0.0) * reference,
    };
    let centre = crate::centre_meteo(&cameras);
    let d = centre.distance(en_cours.origine).max(50.0);
    for (mut l, mut t, mut v) in &mut lumieres {
        if !reglages.lumiere_scene {
            cacher(&mut v);
            continue;
        }
        // Lumière ponctuelle : E = I / (4π d²) à la caméra.
        let e = eclairement_camera(&reglages, eclat, en_cours.proximite, reference);
        l.intensity = e * 4.0 * std::f32::consts::PI * d * d;
        l.range = d * 2.5 + 500.0;
        t.translation = en_cours.origine;
        if *v != Visibility::Visible {
            *v = Visibility::Visible;
        }
    }
    let visible = en_cours.au_sol && reglages.trait_visible && eclat > 0.22;
    for mut t in &mut traits {
        echelle_trait(&mut t, visible);
    }
}

/// Points d'un trait de foudre et intensité de chaque branche (calcul pur, testable).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TraitCalcule {
    /// Polylignes (repère local : pied du trait à l'origine, Y en haut), avec leur intensité (0..1) et leur
    /// demi-largeur (m).
    pub branches: Vec<(Vec<Vec3>, f32, f32)>,
    /// Direction horizontale vers la caméra (orientation des rubans).
    pub vers_camera: Vec3,
}

/// Points au plus d'une branche principale (6 subdivisions).
const NIVEAUX_CANAL: u32 = 6;
/// Branches secondaires au plus.
const BRANCHES_MAX: u32 = 6;

/// Trait de foudre de la base des nuages (`hauteur`, m) au sol (y = 0), déterministe pour une graine.
pub fn calculer_trait(graine: u32, hauteur: f32, demi_largeur: f32, vers_camera: Vec3) -> TraitCalcule {
    let mut alea = hash(graine ^ 0x27d4_eb2f).max(1);
    let mut tirer = move || {
        alea = hash(alea.wrapping_add(0x9e37_79b9));
        (alea & 0x00ff_ffff) as f32 / 16_777_216.0
    };
    let hauteur = if hauteur.is_finite() {
        hauteur.clamp(50.0, 10_000.0)
    } else {
        1500.0
    };
    let demi_largeur = if demi_largeur.is_finite() {
        demi_largeur.clamp(0.1, 50.0)
    } else {
        1.5
    };
    let vers_camera = vers_camera.normalize_or(Vec3::Z);
    let droite = Vec3::Y.cross(vers_camera).normalize_or(Vec3::X);
    let mut branches = Vec::with_capacity(1 + BRANCHES_MAX as usize);

    let haut = Vec3::new(
        (tirer() - 0.5) * hauteur * 0.3,
        hauteur,
        (tirer() - 0.5) * hauteur * 0.1,
    );
    let principal = deplacer_milieux(
        haut,
        Vec3::ZERO,
        NIVEAUX_CANAL,
        0.32,
        droite,
        vers_camera,
        &mut tirer,
    );
    let n = principal.len();
    let nb = 3 + (tirer() * (BRANCHES_MAX - 2) as f32) as u32;
    for _ in 0..nb.min(BRANCHES_MAX) {
        // Départ dans les deux premiers tiers du canal, vers le bas et sur le côté.
        let i = 3 + (tirer() * (n as f32 * 0.6)) as usize;
        let depart = principal[i.min(n - 1)];
        let cote = if tirer() < 0.5 { -1.0 } else { 1.0 };
        let longueur = hauteur * (0.12 + 0.25 * tirer());
        let fin = depart
            + droite * cote * longueur * (0.5 + 0.5 * tirer())
            + Vec3::NEG_Y * longueur * (0.5 + 0.6 * tirer());
        let fin = Vec3::new(fin.x, fin.y.max(hauteur * 0.05), fin.z);
        let branche = deplacer_milieux(depart, fin, 4, 0.35, droite, vers_camera, &mut tirer);
        branches.push((branche, 0.35 + 0.3 * tirer(), demi_largeur * 0.55));
    }
    branches.insert(0, (principal, 1.0, demi_largeur));
    TraitCalcule {
        branches,
        vers_camera,
    }
}

/// Déplacement des milieux : chaque segment est coupé en deux et son milieu déplacé de `ecart` × sa longueur,
/// surtout dans le plan face à la caméra. `niveaux` subdivisions : 2^niveaux + 1 points.
fn deplacer_milieux(
    a: Vec3,
    b: Vec3,
    niveaux: u32,
    ecart: f32,
    droite: Vec3,
    profondeur: Vec3,
    tirer: &mut impl FnMut() -> f32,
) -> Vec<Vec3> {
    let mut points = Vec::with_capacity((1usize << niveaux) + 1);
    points.push(a);
    points.push(b);
    for _ in 0..niveaux {
        let mut suivants = Vec::with_capacity(points.len() * 2 - 1);
        for w in points.windows(2) {
            let l = w[0].distance(w[1]);
            let m = (w[0] + w[1]) * 0.5
                + droite * (tirer() - 0.5) * l * ecart
                + profondeur * (tirer() - 0.5) * l * ecart * 0.4;
            suivants.push(w[0]);
            suivants.push(m);
        }
        if let Some(&fin) = points.last() {
            suivants.push(fin);
        }
        points = suivants;
    }
    points
}

/// Rubans (3 sommets par point : bord transparent, cœur, bord transparent) dans `maillage`.
fn remplir_maillage(maillage: &mut Mesh, t: &TraitCalcule) {
    let total: usize = t.branches.iter().map(|(p, ..)| p.len()).sum();
    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(total.max(2) * 3);
    let mut couleurs: Vec<[f32; 4]> = Vec::with_capacity(total.max(2) * 3);
    let mut indices: Vec<u32> = Vec::with_capacity(total * 12);
    for (points, intensite, demi) in &t.branches {
        let premier = positions.len() as u32;
        let n = points.len();
        for i in 0..n {
            let avant = points[i.saturating_sub(1)];
            let apres = points[(i + 1).min(n - 1)];
            let tangente = (apres - avant).normalize_or(Vec3::NEG_Y);
            let cote = tangente.cross(t.vers_camera).normalize_or(Vec3::X) * *demi;
            let p = points[i];
            // S'amincit un peu vers l'extrémité.
            let k = 1.0 - 0.4 * i as f32 / n.max(1) as f32;
            for (q, a) in [(p - cote * k, 0.0), (p, 1.0), (p + cote * k, 0.0)] {
                positions.push(q.to_array());
                couleurs.push([*intensite, *intensite, *intensite, a]);
            }
        }
        for i in 0..n.saturating_sub(1) as u32 {
            let s = premier + i * 3;
            let s2 = s + 3;
            indices.extend_from_slice(&[
                s,
                s + 1,
                s2 + 1,
                s,
                s2 + 1,
                s2,
                s + 1,
                s + 2,
                s2 + 2,
                s + 1,
                s2 + 2,
                s2 + 1,
            ]);
        }
    }
    if indices.is_empty() {
        // Maillage vide mais valide (avant le premier éclair).
        positions = vec![[0.0; 3]; 3];
        couleurs = vec![[0.0; 4]; 3];
        indices = vec![0, 1, 2];
    }
    let normales = vec![[0.0, 1.0, 0.0]; positions.len()];
    maillage.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    maillage.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normales);
    maillage.insert_attribute(Mesh::ATTRIBUTE_COLOR, couleurs);
    maillage.insert_indices(Indices::U32(indices));
}

/// Éclairement (lux) qu'une exposition `ev100` rend « normalement exposé » : E = C · 2^EV / 100, avec la
/// constante des posemètres à lumière incidente C = 250.
pub fn eclairement_reference(ev100: f32) -> f32 {
    2.5 * ops::exp2(ev100.clamp(-10.0, 25.0))
}

/// Éclairement (lux) de la lumière du flash à la caméra, pour l'éclat `eclat`, la proximité et l'éclairement de
/// référence de l'exposition (`reference_lux`) donnés.
pub fn eclairement_camera(reglages: &ReglagesEclairs, eclat: f32, proximite: f32, reference_lux: f32) -> f32 {
    let e = eclat.clamp(0.0, 1.0)
        * reglages.eclairement_relatif.max(0.0)
        * reference_lux.max(0.0)
        * (0.15 + 0.85 * proximite.clamp(0.0, 1.0));
    if e.is_finite() { e } else { 0.0 }
}

/// Temps (s) avant que le tonnerre d'un éclair à `distance_m` ne parvienne à la caméra (vitesse du son 343 m/s).
pub fn retard_tonnerre(distance_m: f32) -> f32 {
    if distance_m.is_finite() {
        distance_m.max(0.0) / crate::orage::VITESSE_SON
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trait_borne_et_deterministe() {
        let a = calculer_trait(42, 1500.0, 4.0, Vec3::Z);
        assert_eq!(a, calculer_trait(42, 1500.0, 4.0, Vec3::Z));
        assert_ne!(a, calculer_trait(43, 1500.0, 4.0, Vec3::Z));
        let points: usize = a.branches.iter().map(|(p, ..)| p.len()).sum();
        assert!(
            points <= (1 << NIVEAUX_CANAL) + 1 + BRANCHES_MAX as usize * 17,
            "{points}"
        );
        let (principal, intensite, _) = &a.branches[0];
        assert_eq!(*intensite, 1.0);
        assert!(
            (principal[0].y - 1500.0).abs() < 1e-3,
            "part de la base des nuages"
        );
        assert_eq!(
            *principal.last().unwrap_or(&Vec3::NAN),
            Vec3::ZERO,
            "touche le sol au pied"
        );
        for (p, i, l) in &a.branches {
            assert!(p.iter().all(|v| v.is_finite() && v.y > -400.0 && v.y < 2200.0));
            assert!((0.0..=1.0).contains(i) && *l > 0.0);
        }
        // Entrées invalides : rien de non fini.
        let b = calculer_trait(1, f32::NAN, f32::INFINITY, Vec3::ZERO);
        assert!(b.branches.iter().all(|(p, ..)| p.iter().all(|v| v.is_finite())));
    }

    #[test]
    fn maillage_du_trait_valide() {
        let t = calculer_trait(9, 1500.0, 4.0, Vec3::X);
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        remplir_maillage(&mut m, &t);
        let n = m.count_vertices();
        let triangles = m.indices().map_or(0, |i| i.len() / 3);
        assert!(triangles > 100 && triangles < 1000, "{triangles}");
        assert!(m.indices().is_some_and(|i| i.iter().all(|k| k < n)));
        // Avant tout éclair : maillage vide mais valide.
        let mut vide = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        remplir_maillage(&mut vide, &TraitCalcule::default());
        assert_eq!(vide.count_vertices(), 3);
    }

    #[test]
    fn un_eclair_allume_le_flash_puis_s_eteint() {
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, crate::McfMeteoPlugin, McfEclairsPlugin))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(20),
            ));
        app.world_mut().spawn((Camera3d::default(), crate::CameraMeteo));
        app.update();
        app.update();
        let e = app.world_mut().resource_mut::<Orage>().provoquer(1.0, 90.0, true);
        app.world_mut().write_message(e);
        app.update();
        let f = *app.world().resource::<FlashEclair>();
        assert!(f.eclairement_lux > 0.0, "flash allumé : {f:?}");
        assert!(f.position.x > 100.0, "vers +X : {f:?}");
        let mut lumieres = app
            .world_mut()
            .query_filtered::<(&Visibility, &PointLight), With<LumiereEclair>>();
        let (v, l) = lumieres.single(app.world()).expect("une lumière d'éclair");
        assert_eq!(*v, Visibility::Visible);
        assert!(l.intensity > 0.0);
        for _ in 0..60 {
            app.update();
        }
        assert_eq!(app.world().resource::<FlashEclair>().eclairement_lux, 0.0);
        let (v, _) = lumieres.single(app.world()).expect("une lumière d'éclair");
        assert_eq!(*v, Visibility::Hidden);
    }

    #[test]
    fn eclairement_et_retard() {
        let r = ReglagesEclairs::default();
        let reference = eclairement_reference(Exposure::EV100_SUNLIGHT);
        assert!((reference - 81_920.0).abs() < 1.0, "{reference}");
        assert_eq!(eclairement_camera(&r, 0.0, 1.0, reference), 0.0);
        assert!(
            eclairement_camera(&r, 1.0, 1.0, reference) > 5.0 * eclairement_camera(&r, 1.0, 0.0, reference)
        );
        assert_eq!(eclairement_camera(&r, 1.0, 1.0, f32::INFINITY), 0.0);
        assert!((retard_tonnerre(3430.0) - 10.0).abs() < 1e-3);
        assert_eq!(retard_tonnerre(f32::NAN), 0.0);
    }
}

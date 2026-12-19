//! Caméras : Plan (orthographique, verticale, nord en haut) et 3D (orbite autour d'une cible). Les deux regardent la
//! même scène ; seules leurs couches de rendu diffèrent (style plan / style 3D).
//!
//! Plan : molette = zoom vers le curseur, clic droit ou molette maintenus = déplacer, flèches.
//!
//! 3D en édition : caméra libre inspirée de l'éditeur Eden d'Arma 3 ([`naviguer_libre`]). Clic droit maintenu =
//! regarder autour (la caméra tourne sur place) ; Alt + clic droit = tourner autour du point sous la souris ;
//! molette = avancer vers le point sous la souris (jusqu'à 30 cm) ; clic molette = glisser ; ZQSD / WASD (touches
//! physiques) = se déplacer, A / E (AZERTY ; Q / E en QWERTY) = monter / descendre. La vitesse suit la hauteur
//! au-dessus du sol (lente près d'une étagère, rapide au-dessus de la carte), Maj = ×4, Alt = ×¼ ; la caméra garde
//! sa hauteur au-dessus du sol en se déplaçant et ne passe jamais sous le terrain.
//!
//! 3D en conduite, promenade et navigation : orbite autour du véhicule, du personnage ou du navire (clic droit =
//! tourner, molette = distance) ; le clavier est au mode.

use bevy::{
    camera::{Exposure, Hdr, Viewport, visibility::RenderLayers},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    light::AtmosphereEnvironmentMapLight,
    math::ops,
    pbr::AtmosphereSettings,
    prelude::*,
    window::PrimaryWindow,
};

use super::{COUCHE_3D, COUCHE_PLAN, Disposition, Edition, Projet, ZoneVues};

/// Les deux vues.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vue {
    /// Plan orthographique.
    Plan,
    /// Perspective.
    Perspective,
}

/// Réglages de la caméra 3D.
#[derive(Resource, Debug, Clone, Copy)]
pub struct Orbite {
    /// Point visé.
    pub cible: Vec3,
    /// Distance à la cible (m).
    pub distance: f32,
    /// Lacet (rad).
    pub lacet: f32,
    /// Tangage (rad, positif = vue plongeante).
    pub tangage: f32,
    /// Hauteur ajoutée au-dessus du sol (A / E), m.
    pub elevation: f32,
}

/// Plan : centre visé et mètres par pixel logique.
#[derive(Resource, Debug, Clone, Copy)]
pub struct VuePlan {
    /// Centre `(x, z)`.
    pub centre: Vec2,
    /// Mètres par pixel.
    pub m_par_px: f32,
}

pub struct CamerasPlugin;

impl Plugin for CamerasPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(crate::moteur::Module::Carte),
            creer.in_set(crate::moteur::Preparation::Principale),
        )
        .add_systems(
            Update,
            (disposer, naviguer_plan, naviguer_3d, raccourcis_vues).in_set(crate::moteur::CARTE),
        )
        .add_systems(
            PostUpdate,
            appliquer
                .before(TransformSystems::Propagate)
                .in_set(crate::moteur::CARTE),
        );
    }
}

/// Fond du Plan quand il est seul à l'écran.
const FOND_PLAN: ClearColorConfig = ClearColorConfig::Custom(Color::srgb(0.93, 0.93, 0.9));

/// Altitude de la caméra Plan : au-dessus de tout relief autorisé.
fn hauteur_plan(projet: &Projet) -> f32 {
    projet.carte.manifeste.altitude_max_m as f32 + 600.0
}

fn creer(mut commands: Commands, projet: Res<Projet>) {
    let (a, b) = projet.carte.manifeste.bornes();
    let centre = Vec2::new(((a[0] + b[0]) * 0.5) as f32, ((a[1] + b[1]) * 0.5) as f32);
    let cote = (b[0] - a[0]).max(b[1] - a[1]) as f32;
    commands.insert_resource(VuePlan {
        centre,
        m_par_px: cote / 700.0,
    });
    commands.insert_resource(Orbite {
        cible: Vec3::new(centre.x, 0.0, centre.y),
        distance: cote * 0.9,
        lacet: 0.6,
        tangage: 0.75,
        elevation: 0.0,
    });
    let haut = hauteur_plan(&projet);
    commands.spawn((
        Vue::Plan,
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection {
            near: 0.0,
            far: haut + 1_000.0,
            ..OrthographicProjection::default_3d()
        }),
        // La 3D dessine d'abord : un effacement vide toute l'image (pas seulement le viewport), le Plan vient donc
        // en second et n'efface le fond que s'il est seul (voir `disposer`).
        Camera {
            order: 1,
            clear_color: FOND_PLAN,
            ..default()
        },
        // Même format d'image que la 3D (HDR) : les deux vues partagent la même texture, le Plan dessine par-dessus
        // (mini-carte, vue partagée) au lieu d'écrire dans une texture à part. Aplats sans éclairage : l'exposition
        // ne les change pas.
        Hdr,
        // En HDR, le tonemapping est une passe sur **toute** l'image partagée (pas seulement le viewport) : le Plan,
        // qui passe après la 3D, la tonemapperait une seconde fois. Sans tonemapping, ses aplats gardent aussi leurs
        // couleurs exactes.
        Tonemapping::None,
        DebandDither::Disabled,
        RenderLayers::from_layers(&[0, COUCHE_PLAN]),
        // Nord (−Z) en haut de l'écran.
        Transform::from_xyz(centre.x, haut, centre.y)
            .looking_at(Vec3::new(centre.x, 0.0, centre.y), -Vec3::Z),
    ));
    commands.spawn((
        Vue::Perspective,
        // La végétation (`mcf_monde::rendu::nature`) se tire autour de cette caméra.
        // La lueur de la ville choisit aussi ses zones dessinées autour de cette caméra (tuple imbriqué : Bevy
        // limite un bundle à 15 éléments).
        (mcf_monde::rendu::OeilNature, mcf_ambiance::lueur::OeilLueur),
        // La pluie, la neige et la carte des abris suivent cette caméra (pas celle du Plan).
        mcf_meteo::CameraMeteo,
        mcf_meteo::gouttes::GouttesObjectif::default(),
        // Origine des portées d'affichage (`VisibilityRange`) dans les passes d'ombre. Sans elle, Bevy prend la
        // caméra de fenêtre au plus petit numéro d'entité : le Plan, posé très haut au-dessus de la carte. Tous les
        // modèles à portée (bâtiments, décor, arbres) sortaient alors des cartes d'ombre du soleil : aucune ombre
        // portée (E3, 2026-12-15). Bevy amont : la recherche de la caméra d'une vue d'ombre directionnelle
        // (`prepare_view_uniforms`, `auxiliary_entity`) prend une entité du monde principal pour une entité du
        // monde de rendu ; elle échoue et retombe sur cette origine.
        bevy::camera::ShadowLodOrigin,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            near: 0.5,
            far: 40_000.0,
            ..default()
        }),
        Camera {
            order: 0,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderLayers::from_layers(&[0, COUCHE_3D]),
        // Ciel physique (diffusion de Rayleigh / Mie) : le ciel, la brume lointaine (perspective aérienne) et la
        // lumière ambiante suivent la position du soleil. Unités réelles : soleil en lux, exposition « plein jour ».
        AtmosphereSettings {
            aerial_view_lut_max_distance: (cote * 8.0).clamp(4_000.0, 40_000.0),
            ..default()
        },
        AtmosphereEnvironmentMapLight::default(),
        // Nuages volumétriques de la météo (aussi dans les reflets et la lumière ambiante du ciel).
        mcf_meteo::NuagesVolumetriques::default(),
        Exposure::SUNLIGHT,
        Tonemapping::AcesFitted,
        Transform::default(),
    ));
}

/// Rectangle logique de chaque vue selon la disposition.
pub fn rect_de(vue: Vue, zone: Rect, disposition: Disposition) -> Option<Rect> {
    match (disposition, vue) {
        (Disposition::Plan, Vue::Plan) | (Disposition::Perspective, Vue::Perspective) => Some(zone),
        // Mini-carte : le Plan en incrustation, en bas à droite de la 3D.
        (Disposition::Perspective, Vue::Plan) => {
            let cote = (zone.width().min(zone.height()) * 0.3).clamp(150.0, 340.0);
            let fin = zone.max - Vec2::splat(12.0);
            Some(Rect::from_corners(fin - Vec2::splat(cote), fin))
        }
        (Disposition::Partagee, Vue::Plan) => Some(Rect::from_corners(
            zone.min,
            Vec2::new(zone.center().x, zone.max.y),
        )),
        (Disposition::Partagee, Vue::Perspective) => Some(Rect::from_corners(
            Vec2::new(zone.center().x, zone.min.y),
            zone.max,
        )),
        _ => None,
    }
}

/// Vue sous le curseur (hors panneaux).
pub fn vue_sous(curseur: Vec2, zone: &ZoneVues, disposition: Disposition) -> Option<Vue> {
    if zone.souris_sur_ui {
        return None;
    }
    [Vue::Plan, Vue::Perspective]
        .into_iter()
        .find(|v| rect_de(*v, zone.rect, disposition).is_some_and(|r| r.contains(curseur)))
}

fn disposer(
    window: Single<&Window, With<PrimaryWindow>>,
    zone: Res<ZoneVues>,
    edition: Res<Edition>,
    mut cameras: Query<(&Vue, &mut Camera)>,
) {
    let f = window.scale_factor();
    let taille = UVec2::new(window.physical_width(), window.physical_height());
    for (vue, mut camera) in &mut cameras {
        // Mini-carte (vue 3D) : le Plan reste inactif, la vignette est une image (`minicarte.rs`, E3 étape 1).
        let mini = *vue == Vue::Plan && edition.disposition == Disposition::Perspective;
        let Some(r) = rect_de(*vue, zone.rect, edition.disposition)
            .filter(|r| r.width() >= 8.0 && r.height() >= 8.0 && !mini)
        else {
            if *vue == Vue::Perspective {
                // La 3D cachée (Plan seul, première image avant la mesure des panneaux) reste active sur 1 pixel :
                // désactivée, Bevy 0.20.1 prépare quand même la sonde d'éclairage du ciel
                // (`AtmosphereEnvironmentMapLight`) sans vue ni tampon de transformations, et panique
                // (`bevy_pbr/src/atmosphere/environment.rs:124`). Le Plan, dessiné ensuite, recouvre ce pixel.
                camera.is_active = true;
                camera.viewport = Some(Viewport {
                    physical_position: UVec2::ZERO,
                    physical_size: UVec2::ONE,
                    ..default()
                });
            } else {
                camera.is_active = false;
            }
            continue;
        };
        let pos = (r.min * f).as_uvec2().min(taille.saturating_sub(UVec2::ONE));
        let dim = (r.size() * f).as_uvec2().max(UVec2::ONE).min(taille - pos);
        camera.is_active = true;
        if *vue == Vue::Plan {
            // Partagée ou mini-carte : la 3D a déjà effacé l'image ; le fond du Plan est un aplat de la scène.
            camera.clear_color = if edition.disposition != Disposition::Plan {
                ClearColorConfig::None
            } else {
                FOND_PLAN
            };
        }
        camera.viewport = Some(Viewport {
            physical_position: pos,
            physical_size: dim,
            ..default()
        });
    }
}

pub(super) fn molette(scroll: &AccumulatedMouseScroll) -> f32 {
    match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    }
}

fn naviguer_plan(
    window: Single<&Window, With<PrimaryWindow>>,
    boutons: Res<ButtonInput<MouseButton>>,
    touches: Res<ButtonInput<KeyCode>>,
    mouvement: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    temps: Res<Time>,
    zone: Res<ZoneVues>,
    edition: Res<Edition>,
    mut plan: ResMut<VuePlan>,
) {
    // Mini-carte : cadrage fixe sur toute la carte (voir `appliquer`).
    if edition.disposition == Disposition::Perspective {
        return;
    }
    let Some(rect) = rect_de(Vue::Plan, zone.rect, edition.disposition) else {
        return;
    };
    let curseur = window.cursor_position();
    let survole = curseur.is_some_and(|c| vue_sous(c, &zone, edition.disposition) == Some(Vue::Plan));
    if survole && let Some(c) = curseur {
        let m = molette(&scroll);
        if m != 0.0 {
            // Zoom vers le curseur : le point sous la souris reste fixe.
            let avant = plan.centre + (c - rect.center()) * plan.m_par_px;
            plan.m_par_px = (plan.m_par_px * ops::powf(0.85, m)).clamp(0.02, 40.0);
            plan.centre = avant - (c - rect.center()) * plan.m_par_px;
        }
        if boutons.pressed(MouseButton::Right) || boutons.pressed(MouseButton::Middle) {
            let m = plan.m_par_px;
            plan.centre -= mouvement.delta * m;
        }
    }
    if !zone.clavier_ui {
        let mut d = Vec2::ZERO;
        for (k, v) in [
            (KeyCode::ArrowLeft, Vec2::NEG_X),
            (KeyCode::ArrowRight, Vec2::X),
            (KeyCode::ArrowUp, Vec2::NEG_Y),
            (KeyCode::ArrowDown, Vec2::Y),
        ] {
            if touches.pressed(k) {
                d += v;
            }
        }
        let m = plan.m_par_px;
        plan.centre += d * m * 600.0 * temps.delta_secs();
    }
}

/// Direction de la cible vers l'œil (unitaire) pour un lacet et un tangage.
pub fn direction(lacet: f32, tangage: f32) -> Vec3 {
    let (s, c) = ops::sin_cos(lacet);
    let (ts, tc) = ops::sin_cos(tangage);
    Vec3::new(s * tc, ts, c * tc)
}

/// Position de l'œil de la caméra 3D.
pub fn oeil(o: &Orbite) -> Vec3 {
    o.cible + Vec3::Y * o.elevation + direction(o.lacet, o.tangage) * o.distance
}

/// Tangage de la caméra libre : de presque à l'horizontale vers le haut (−75°) à la verticale vers le bas.
const TANGAGE_LIBRE: (f32, f32) = (-1.3, 1.55);
/// Distance minimale entre l'œil et le point visé à la molette (m) : poser un petit objet sur une étagère.
const APPROCHE_MIN_M: f32 = 0.3;
/// Hauteur minimale de l'œil au-dessus du terrain (m).
const GARDE_SOL_M: f32 = 0.15;
/// Rotation par pixel de souris (rad).
const ROTATION_PAR_PX: f32 = 0.004;

/// Réglages de vitesse de la caméra libre selon les touches tenues : Maj = ×4, Alt = ×¼.
pub fn facteur_vitesse(maj: bool, alt: bool) -> f32 {
    match (maj, alt) {
        (true, false) => 4.0,
        (false, true) => 0.25,
        _ => 1.0,
    }
}

/// Échelle de vitesse de la caméra libre (m/s à facteur 1) : la hauteur de l'œil au-dessus du sol, au moins 2 m
/// (on avance d'environ sa hauteur par seconde, comme dans Eden).
pub fn echelle_vitesse(hauteur_sol: f32) -> f32 {
    hauteur_sol.clamp(2.0, 4_000.0)
}

/// Nouvel œil après `crans` de molette vers `cible` : la distance est multipliée par 0,8 par cran (divisée en
/// reculant), jamais sous [`APPROCHE_MIN_M`].
pub fn approcher(oeil: Vec3, cible: Vec3, crans: f32) -> Vec3 {
    let v = oeil - cible;
    let d = v.length();
    if d < 1e-4 {
        return oeil;
    }
    let nd = (d * ops::powf(0.8, crans)).clamp(APPROCHE_MIN_M, 20_000.0);
    cible + v / d * nd
}

/// Distance de l'œil au sol le long de la vue (plan horizontal à la hauteur du sol sous l'œil), pour la cible de
/// l'orbite ; 50 m si l'on regarde à l'horizontale ou vers le haut.
pub fn distance_visee(hauteur_sol: f32, tangage: f32) -> f32 {
    let ts = ops::sin(tangage);
    if ts < 0.02 {
        return 50.0;
    }
    (hauteur_sol.max(0.0) / ts).clamp(0.5, 20_000.0)
}

#[allow(clippy::too_many_arguments)]
fn naviguer_3d(
    window: Single<&Window, With<PrimaryWindow>>,
    boutons: Res<ButtonInput<MouseButton>>,
    touches: Res<ButtonInput<KeyCode>>,
    mouvement: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    temps: Res<Time>,
    zone: Res<ZoneVues>,
    edition: Res<Edition>,
    mut projet: ResMut<Projet>,
    mut orbite: ResMut<Orbite>,
    // Pivot de la rotation Alt + clic droit (point sous la souris à l'appui).
    mut pivot: Local<Option<Vec3>>,
) {
    let curseur = window.cursor_position();
    let survole = curseur.is_some_and(|c| vue_sous(c, &zone, edition.disposition) == Some(Vue::Perspective));
    let mode = edition.promenade || edition.navigation || edition.conduite;
    if !mode {
        naviguer_libre(
            survole,
            &boutons,
            &touches,
            &mouvement,
            &scroll,
            temps.delta_secs(),
            &zone,
            &edition,
            &mut projet,
            &mut orbite,
            &mut pivot,
        );
        return;
    }
    *pivot = None;
    if survole {
        let m = molette(&scroll);
        if m != 0.0 {
            orbite.distance = (orbite.distance * ops::powf(0.88, m)).clamp(5.0, 20_000.0);
        }
        if boutons.pressed(MouseButton::Right) {
            orbite.lacet -= mouvement.delta.x * 0.005;
            orbite.tangage = (orbite.tangage + mouvement.delta.y * 0.005).clamp(0.05, 1.55);
        }
        if boutons.pressed(MouseButton::Middle) {
            let (s, c) = ops::sin_cos(orbite.lacet);
            let droite = Vec3::new(c, 0.0, -s);
            let avant = Vec3::new(-s, 0.0, -c);
            let k = orbite.distance * 0.0015;
            orbite.cible += (-droite * mouvement.delta.x + avant * mouvement.delta.y) * k;
        }
    }
}

/// Caméra libre de l'édition (façon Eden) : l'œil bouge, la cible de l'orbite est recalculée devant lui.
#[allow(clippy::too_many_arguments)]
fn naviguer_libre(
    survole: bool,
    boutons: &ButtonInput<MouseButton>,
    touches: &ButtonInput<KeyCode>,
    mouvement: &AccumulatedMouseMotion,
    scroll: &AccumulatedMouseScroll,
    dt: f32,
    zone: &ZoneVues,
    edition: &Edition,
    projet: &mut Projet,
    orbite: &mut Orbite,
    pivot: &mut Option<Vec3>,
) {
    let carte = &mut projet.carte;
    let mut sol = |p: Vec3| -> f32 {
        let q = [f64::from(p.x), f64::from(p.z)];
        if carte.manifeste.contient(q) {
            let d = carte.derive();
            let y = f64::from(p.y);
            d.grottes
                .values()
                .filter(|g| g.genre == mcf_carte::paysage::GenreSouterrain::Tunnel)
                .filter_map(|g| {
                    let (ecart, sol) = g.proche(q)?;
                    (ecart <= g.demi_largeur && y >= sol - 0.3 && y < sol + g.voute(ecart)).then_some(sol)
                })
                .max_by(f64::total_cmp)
                .unwrap_or_else(|| d.terrain.hauteur(q)) as f32
        } else {
            0.0
        }
    };
    let alt = touches.pressed(KeyCode::AltLeft) || touches.pressed(KeyCode::AltRight);
    let maj = touches.pressed(KeyCode::ShiftLeft) || touches.pressed(KeyCode::ShiftRight);
    let ctrl = touches.pressed(KeyCode::ControlLeft) || touches.pressed(KeyCode::ControlRight);
    let mut o = oeil(orbite);
    let (mut lacet, mut tangage) = (
        orbite.lacet,
        orbite.tangage.clamp(TANGAGE_LIBRE.0, TANGAGE_LIBRE.1),
    );
    let echelle = echelle_vitesse(o.y - sol(o));
    let facteur = facteur_vitesse(maj, alt);
    // Point sous la souris dans la vue 3D (terrain), s'il y en a un.
    let vise = edition
        .curseur
        .filter(|_| edition.vue_curseur == Some(Vue::Perspective))
        .map(|(p, h)| Vec3::new(p[0] as f32, h as f32, p[1] as f32));
    let avant_h = Vec3::new(-ops::sin(lacet), 0.0, -ops::cos(lacet));
    let droite = Vec3::new(ops::cos(lacet), 0.0, -ops::sin(lacet));
    let mut bouge = false;
    if survole {
        let m = molette(scroll);
        if m != 0.0 {
            o = match vise {
                Some(t) => approcher(o, t, m),
                None => o - direction(lacet, tangage) * echelle * 0.3 * m,
            };
            bouge = true;
        }
        if boutons.just_pressed(MouseButton::Right) {
            *pivot = if alt {
                vise.or(Some(o - direction(lacet, tangage) * orbite.distance))
            } else {
                None
            };
        }
        if boutons.pressed(MouseButton::Right) {
            let d_lacet = -mouvement.delta.x * ROTATION_PAR_PX;
            let t = (tangage + mouvement.delta.y * ROTATION_PAR_PX).clamp(TANGAGE_LIBRE.0, TANGAGE_LIBRE.1);
            let d_tangage = t - tangage;
            if let Some(p) = *pivot {
                // Rotation rigide de la caméra autour du pivot : le point reste au même endroit de l'image.
                let axe_droite = Vec3::new(ops::cos(lacet), 0.0, -ops::sin(lacet));
                let r = Quat::from_rotation_y(d_lacet) * Quat::from_axis_angle(axe_droite, -d_tangage);
                o = p + r * (o - p);
            }
            lacet += d_lacet;
            tangage = t;
        }
        if boutons.pressed(MouseButton::Middle) {
            let k = echelle * 0.002;
            o += (-droite * mouvement.delta.x + avant_h * mouvement.delta.y) * k;
            bouge = true;
        }
    }
    if !boutons.pressed(MouseButton::Right) {
        *pivot = None;
    }
    // Ctrl tenu : raccourcis (Ctrl+S, Ctrl+D…), la caméra ne bouge pas au clavier.
    if edition.disposition != Disposition::Plan && !zone.clavier_ui && !ctrl {
        let mut d = Vec3::ZERO;
        for (k, v) in [
            (KeyCode::KeyW, avant_h),
            (KeyCode::KeyS, -avant_h),
            (KeyCode::KeyA, -droite),
            (KeyCode::KeyD, droite),
        ] {
            if touches.pressed(k) {
                d += v;
            }
        }
        if d != Vec3::ZERO {
            // Garde la hauteur au-dessus du sol en se déplaçant (on suit le relief).
            let avant = sol(o);
            o += d.normalize() * echelle * facteur * dt;
            o.y += sol(o) - avant;
            bouge = true;
        }
        // A / E (touches physiques Q / E en QWERTY) : monter / descendre.
        let v = touches.pressed(KeyCode::KeyQ) as i32 - touches.pressed(KeyCode::KeyE) as i32;
        if v != 0 {
            o.y += v as f32 * echelle * 0.8 * facteur * dt;
            bouge = true;
        }
    }
    o.x = o.x.clamp(-40_000.0, 40_000.0);
    o.z = o.z.clamp(-40_000.0, 40_000.0);
    let s = sol(o);
    o.y = o.y.clamp(s + GARDE_SOL_M, 12_000.0);
    // Rien n'a bougé : l'orbite reste telle quelle (un autre module ou le pont distant a pu la régler).
    if !bouge && lacet == orbite.lacet && tangage == orbite.tangage && o == oeil(orbite) {
        return;
    }
    let d = distance_visee(o.y - s, tangage);
    orbite.lacet = lacet;
    orbite.tangage = tangage;
    orbite.elevation = 0.0;
    orbite.distance = d;
    orbite.cible = o - direction(lacet, tangage) * d;
}

fn raccourcis_vues(touches: Res<ButtonInput<KeyCode>>, zone: Res<ZoneVues>, mut edition: ResMut<Edition>) {
    if zone.clavier_ui {
        return;
    }
    // F1 : Plan seul, F2 : 3D (avec mini-carte), F3 : Plan et 3D côte à côte.
    for (k, d) in [
        (KeyCode::F1, Disposition::Plan),
        (KeyCode::F2, Disposition::Perspective),
        (KeyCode::F3, Disposition::Partagee),
    ] {
        if touches.just_pressed(k) {
            edition.disposition = d;
            return;
        }
    }
    // En navigation, Tab passe d'un navire à l'autre (module `navires`).
    // En pilotage, Tab change le niveau d'aide (module `pilotage`).
    if edition.navigation || edition.vol || !touches.just_pressed(KeyCode::Tab) {
        return;
    }
    let maj = touches.pressed(KeyCode::ShiftLeft) || touches.pressed(KeyCode::ShiftRight);
    edition.disposition = match (maj, edition.disposition) {
        (true, Disposition::Partagee) => Disposition::Perspective,
        (true, _) => Disposition::Partagee,
        (false, Disposition::Plan) => Disposition::Perspective,
        (false, _) => Disposition::Plan,
    };
}

fn appliquer(
    affichage: Res<super::affichage::Affichage>,
    plan: Res<VuePlan>,
    orbite: Res<Orbite>,
    projet: Res<Projet>,
    zone: Res<ZoneVues>,
    edition: Res<Edition>,
    vues_conduite: Res<super::vues_conduite::VuesConduite>,
    mut cameras: Query<(&Vue, &mut Transform, &mut Projection)>,
) {
    // Mini-carte : toute la carte dans l'incrustation.
    let mini = match (
        edition.disposition,
        rect_de(Vue::Plan, zone.rect, edition.disposition),
    ) {
        (Disposition::Perspective, Some(r)) => {
            let (a, b) = projet.carte.manifeste.bornes();
            let centre = Vec2::new(((a[0] + b[0]) * 0.5) as f32, ((a[1] + b[1]) * 0.5) as f32);
            let cote = (b[0] - a[0]).max(b[1] - a[1]) as f32;
            Some((centre, cote * 1.04 / r.width().min(r.height()).max(1.0)))
        }
        _ => None,
    };
    for (vue, mut t, mut projection) in &mut cameras {
        match vue {
            Vue::Plan => {
                let (centre, m_par_px) = mini.unwrap_or((plan.centre, plan.m_par_px));
                t.translation = Vec3::new(centre.x, hauteur_plan(&projet), centre.y);
                if let Projection::Orthographic(o) = &mut *projection {
                    o.scale = m_par_px;
                }
            }
            Vue::Perspective => {
                if let Projection::Perspective(p) = &mut *projection {
                    p.far = affichage.distance_m;
                }
                // Conduite et vol : pose donnée par les vues de `mcf_core::vues`.
                if let Some(pose) = vues_conduite.pose {
                    *t = pose;
                    continue;
                }
                let cible = orbite.cible + Vec3::Y * orbite.elevation;
                let mut position = oeil(&orbite);
                if edition.promenade
                    && let Some(d) = projet.carte.derive_a_jour()
                {
                    position = mcf_monde::rendu::oeil_promenade(d, cible, position);
                }
                *t = Transform::from_translation(position).looking_at(cible, Vec3::Y);
            }
        }
    }
}

#[cfg(test)]
mod tests_libre {
    use super::*;

    #[test]
    fn molette_vers_le_point_vise_sans_le_traverser() {
        let cible = Vec3::new(10.0, 1.0, 0.0);
        let o = approcher(Vec3::new(10.0, 1.0, 10.0), cible, 1.0);
        assert!((o.distance(cible) - 8.0).abs() < 1e-4);
        // Cent crans : on s'arrête à 30 cm, toujours du même côté.
        let o = approcher(Vec3::new(10.0, 1.0, 10.0), cible, 100.0);
        assert!((o.distance(cible) - APPROCHE_MIN_M).abs() < 1e-4 && o.z > 0.0);
        // En reculant, la distance grandit.
        assert!(approcher(Vec3::new(10.0, 1.0, 10.0), cible, -1.0).distance(cible) > 12.0);
    }

    #[test]
    fn vitesse_selon_la_hauteur() {
        assert_eq!(echelle_vitesse(0.5), 2.0);
        assert_eq!(echelle_vitesse(300.0), 300.0);
        assert_eq!(facteur_vitesse(true, false), 4.0);
        assert_eq!(facteur_vitesse(false, true), 0.25);
        assert_eq!(facteur_vitesse(true, true), 1.0);
    }

    #[test]
    fn cible_au_sol_devant_l_oeil() {
        // 10 m au-dessus du sol, vue à 30° vers le bas : le sol visé est à 20 m.
        assert!((distance_visee(10.0, std::f32::consts::FRAC_PI_6) - 20.0).abs() < 1e-3);
        assert_eq!(distance_visee(10.0, -0.3), 50.0);
        let o = Orbite {
            cible: Vec3::ZERO,
            distance: 20.0,
            lacet: 0.4,
            tangage: std::f32::consts::FRAC_PI_6,
            elevation: 0.0,
        };
        assert!((oeil(&o).y - 10.0).abs() < 1e-3);
    }

    #[test]
    fn rotation_autour_du_pivot_garde_le_point_a_l_ecran() {
        // Le pivot doit rester au même endroit dans le repère de la caméra après la rotation rigide.
        let (lacet, tangage) = (0.7_f32, 0.5_f32);
        let o = Vec3::new(3.0, 8.0, 12.0);
        let p = Vec3::new(1.0, 0.0, 2.0);
        let repere = |l: f32, t: f32, oeil: Vec3| {
            Transform::from_translation(oeil)
                .looking_at(oeil - direction(l, t), Vec3::Y)
                .to_matrix()
                .inverse()
        };
        let avant = repere(lacet, tangage, o).transform_point3(p);
        let (dl, dt) = (0.3_f32, -0.2_f32);
        let axe = Vec3::new(ops::cos(lacet), 0.0, -ops::sin(lacet));
        let r = Quat::from_rotation_y(dl) * Quat::from_axis_angle(axe, -dt);
        let o2 = p + r * (o - p);
        let apres = repere(lacet + dl, tangage + dt, o2).transform_point3(p);
        assert!(avant.distance(apres) < 1e-3, "{avant} {apres}");
    }
}

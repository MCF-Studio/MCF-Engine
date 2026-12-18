//! Navires dans la Carte (`mcf_navire`) : pour essayer la mer de la carte en vrai.
//!
//! N (ou le bouton « ⛵ Naviguer ») met le voilier pirate et la goélette à l'eau, dans l'eau assez profonde la plus
//! proche du point sous la souris (sinon du point visé par la caméra 3D ; clic droit → « Naviguer d'ici » : point
//! choisi, étrave vers ce que regarde la caméra s'il y a assez d'eau, voir `depart`), et donne la barre du premier :
//! - Q / D (touches physiques A / D) : barre à bâbord / tribord ; Z / S (W / S) : établir / réduire la toile ;
//! - Tab : passer d'un navire à l'autre ; clic droit : tourner autour, molette : distance ;
//! - N ou Échap : revenir à l'édition (les navires restent à l'eau, voiles serrées).
//!
//! Les navires flottent sur la houle et avancent au vent de la météo (`mcf_meteo`) : changer la météo (F5 à F9)
//! change la mer et le vent. Il faut une mer : un niveau d'eau dans la carte (étape Relief).
//!
//! Modèles : ceux de `mcf_navire` (`crates/mcf_navire/assets/bateaux/`), lus par la source d'assets `navires://`
//! (lecture seule), déclarée avant `AssetPlugin` par [`declarer_source`]. Rien ici n'écrit dans la carte : les
//! navires sont un essai, pas une donnée du document.

use std::path::PathBuf;

use bevy::{
    asset::io::{AssetSourceBuilder, file::FileAssetReader},
    prelude::*,
};
use bevy_egui::{EguiContexts, egui};
use mcf_carte::Carte;
use mcf_geo::P2;
use mcf_navire::{
    Allure, Barre, EtatNavigation, McfNavirePlugin, McfNavireRenduPlugin, Navire, NavireAuto,
    SimulationNavires, voile::qualite_reglage,
};

use super::{Disposition, Edition, Projet, ZoneVues, camera::Orbite};

/// Source d'assets des modèles de navires.
const SOURCE: &str = "navires";
/// Navires mis à l'eau : nom affiché, modèle (dans `bateaux/`).
const NAVIRES: [(&str, &str); 2] = [
    ("Voilier pirate", "voilier_pirate.glb"),
    ("Goélette", "goelette.glb"),
];
/// Profondeur minimale sous le navire et autour (m) : un voilier de 15 m cale environ 2 m.
const PROFONDEUR_M: f64 = 4.0;
/// Rayon du contrôle de profondeur autour du point (m) : le navire naît au large, pas contre la côte.
const DEGAGEMENT_M: f64 = 120.0;
/// Distance à laquelle on sonde le fond pour tourner l'étrave vers le large (m).
const SONDE_M: f64 = 400.0;
/// Distance maximale de recherche de l'eau autour de la vue (m).
const RECHERCHE_M: f64 = 6_000.0;
/// Pas de la recherche (m).
const PAS_M: f64 = 20.0;
/// Écart entre les deux navires (m).
const ECART_M: f64 = 60.0;
/// Au-delà de cette distance entre la vue et les navires, N les remet à l'eau près de la vue (m).
const RAPPEL_M: f32 = 3_000.0;

/// Dossier des modèles de `mcf_navire`.
fn dossier_assets() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("mcf_navire")
        .join("assets")
}

/// Déclare la source `navires://`. À appeler **avant** `DefaultPlugins` (`AssetPlugin`).
pub fn declarer_source(app: &mut App) {
    let dossier = std::path::absolute(dossier_assets()).unwrap_or_else(|_| dossier_assets());
    app.register_asset_source(
        SOURCE,
        AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(dossier.clone()))),
    );
}

pub struct NaviresPlugin;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct CommandesNavigation;

impl Plugin for NaviresPlugin {
    fn build(&self, app: &mut App) {
        mcf_vehicule::manette::installer(app);
        app.add_plugins((McfNavirePlugin, McfNavireRenduPlugin))
            .configure_sets(FixedUpdate, SimulationNavires.in_set(crate::moteur::CARTE))
            .init_resource::<Navigation>()
            .add_systems(
                Update,
                (basculer, piloter)
                    .chain()
                    .in_set(CommandesNavigation)
                    .in_set(crate::moteur::CARTE),
            );
    }
}

/// Navire mis à l'eau par l'éditeur.
#[derive(Component)]
pub struct Bateau(&'static str);

/// État de la navigation.
#[derive(Resource, Default)]
pub struct Navigation {
    /// Navires à l'eau.
    bateaux: Vec<Entity>,
    /// Indice du navire piloté dans `bateaux`.
    pilote: usize,
    /// Était active à l'image précédente.
    active: bool,
    /// Caméra avant la navigation (distance, tangage, élévation), rendue à la sortie.
    camera_avant: Option<(f32, f32, f32)>,
    /// Mode expert : le joueur règle lui-même les voiles (sinon l'équipage les règle).
    expert: bool,
}

impl Navigation {
    /// Navire piloté, seulement pendant la navigation.
    pub(super) fn navire_pilote(&self) -> Option<Entity> {
        self.active
            .then(|| self.bateaux.get(self.pilote).copied())
            .flatten()
    }
}

/// Vitesse de manœuvre des voiles en mode expert (degrés par seconde), celle de l'équipage.
const MANOEUVRE_DEG_S: f32 = 30.0;

/// L'eau est-elle assez profonde en `p` et autour ?
fn profond(carte: &mut Carte, niveau: f64, p: P2) -> bool {
    let manifeste = carte.manifeste.clone();
    let terrain = &carte.derive().terrain;
    let ok = |q: P2| manifeste.contient(q) && terrain.hauteur(q) < niveau - PROFONDEUR_M;
    ok(p)
        && (0..8).all(|k| {
            let (s, c) = (f64::from(k) * std::f64::consts::FRAC_PI_4).sin_cos();
            ok([p[0] + c * DEGAGEMENT_M, p[1] + s * DEGAGEMENT_M])
        })
}

/// Cap (rotation autour de Y) qui pointe l'avant du navire (+X) vers l'eau la plus profonde à [`SONDE_M`].
fn cap_vers_le_large(carte: &mut Carte, p: P2) -> Quat {
    let manifeste = carte.manifeste.clone();
    let terrain = &carte.derive().terrain;
    let (mut meilleur, mut fond) = (0.0_f64, f64::INFINITY);
    for k in 0..16 {
        let a = std::f64::consts::TAU * f64::from(k) / 16.0;
        let q = [p[0] + a.cos() * SONDE_M, p[1] + a.sin() * SONDE_M];
        let h = if manifeste.contient(q) {
            terrain.hauteur(q)
        } else {
            f64::INFINITY
        };
        if h < fond {
            (meilleur, fond) = (a, h);
        }
    }
    // +X tourné de −a autour de Y pointe vers (cos a, sin a) dans le plan (x, z).
    Quat::from_rotation_y(-meilleur as f32)
}

/// Rotation qui pointe l'étrave (+X du modèle) vers `avant` (direction `(x, z)` au sol).
fn cap_etrave(avant: Vec2) -> Quat {
    // +X tourné de −a autour de Y pointe vers (cos a, sin a).
    Quat::from_rotation_y(-bevy::math::ops::atan2(avant.y, avant.x))
}

/// Point d'eau profonde le plus proche de `depart`, par anneaux de plus en plus larges, à `rayon_max` au plus.
fn chercher_eau(carte: &mut Carte, niveau: f64, depart: P2, rayon_max: f64) -> Option<P2> {
    if profond(carte, niveau, depart) {
        return Some(depart);
    }
    let mut r = PAS_M;
    while r <= rayon_max {
        let n = (std::f64::consts::TAU * r / PAS_M).ceil() as u32;
        for k in 0..n {
            let (s, c) = (std::f64::consts::TAU * f64::from(k) / f64::from(n)).sin_cos();
            let p = [depart[0] + c * r, depart[1] + s * r];
            if profond(carte, niveau, p) {
                return Some(p);
            }
        }
        r += PAS_M;
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn basculer(
    mut commands: Commands,
    touches: Res<ButtonInput<KeyCode>>,
    manettes: Query<&Gamepad, With<mcf_vehicule::ManetteActive>>,
    fenetres: Query<&Window>,
    zone: Res<ZoneVues>,
    assets: Res<AssetServer>,
    mut nav: ResMut<Navigation>,
    mut edition: ResMut<Edition>,
    mut projet: ResMut<Projet>,
    mut orbite: ResMut<Orbite>,
    mut bateaux: Query<(&GlobalTransform, &mut Barre), With<Bateau>>,
) {
    if fenetres.iter().any(|f| f.focused)
        && !zone.clavier_ui
        && (touches.just_pressed(KeyCode::KeyN)
            || (edition.navigation
                && !edition.promenade
                && (touches.just_pressed(KeyCode::Escape)
                    || manettes
                        .iter()
                        .next()
                        .is_some_and(|m| mcf_navire::entree::CommandesManette::lire(m).quitter))))
    {
        edition.navigation = !edition.navigation;
    }
    // Entrée.
    if edition.navigation && !nav.active {
        if edition.promenade || edition.conduite {
            edition.navigation = false;
            projet.echec("Navigation : quittez d'abord la promenade (P) ou la conduite (V).");
            return;
        }
        let Some(niveau) = projet.carte.manifeste.niveau_eau_m else {
            edition.navigation = false;
            projet.echec("Navigation : la carte n'a pas de mer. Réglez un niveau d'eau (étape Relief).");
            return;
        };
        if !dossier_assets().join("bateaux").is_dir() {
            edition.navigation = false;
            projet.echec(format!(
                "Navigation : modèles de navires introuvables ({}).",
                dossier_assets().display()
            ));
            return;
        }
        // Départ (module `depart`) : choisi au menu « Naviguer d'ici », sinon sous la souris, sinon la vue 3D.
        // Navires déjà à l'eau près du départ : on les reprend (sauf départ choisi au menu) ; sinon, mis à l'eau
        // au plus près du départ.
        let choisi = edition.depart.is_some();
        let depart = super::depart::prendre(&mut edition, &orbite);
        let proches = !choisi
            && nav.bateaux.iter().any(|e| {
                bateaux
                    .get(*e)
                    .is_ok_and(|(t, _)| t.translation().xz().distance(depart.xz()) < RAPPEL_M)
            });
        if !proches {
            for e in nav.bateaux.drain(..) {
                commands.entity(e).try_despawn();
            }
            let Some(p) = chercher_eau(&mut projet.carte, niveau, depart.position, RECHERCHE_M) else {
                edition.navigation = false;
                projet.echec(format!(
                    "Navigation : pas d'eau d'au moins {PROFONDEUR_M} m à moins de {} km de la vue 3D. Approchez la \
                     caméra de la mer.",
                    RECHERCHE_M / 1000.0
                ));
                return;
            };
            let second = chercher_eau(&mut projet.carte, niveau, [p[0], p[1] - ECART_M], 400.0);
            for ((nom, fichier), position) in NAVIRES.into_iter().zip([Some(p), second]) {
                let Some(q) = position else { continue };
                let modele = format!("{SOURCE}://bateaux/{fichier}");
                let e = commands
                    .spawn((
                        Name::new(nom),
                        Bateau(nom),
                        WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(modele))),
                        NavireAuto::default(),
                        // Voiles serrées : on établit la toile (Z) une fois à bord.
                        Barre {
                            voilure: 0.0,
                            ..default()
                        },
                        // L'étrave (+X du modèle) vers le cap du départ si le navire est posé au point même,
                        // sinon vers le large.
                        Transform::from_xyz(q[0] as f32, niveau as f32 + 0.5, q[1] as f32).with_rotation(
                            if q == depart.position {
                                cap_etrave(depart.avant())
                            } else {
                                cap_vers_le_large(&mut projet.carte, q)
                            },
                        ),
                    ))
                    .id();
                nav.bateaux.push(e);
            }
            nav.pilote = 0;
        }
        nav.active = true;
        nav.camera_avant = Some((orbite.distance, orbite.tangage, orbite.elevation));
        if let Some(Ok((t, _))) = nav.bateaux.get(nav.pilote).map(|e| bateaux.get(*e)) {
            orbite.cible = t.translation();
        }
        orbite.distance = 34.0;
        orbite.tangage = 0.28;
        orbite.elevation = 5.0;
        edition.disposition = Disposition::Perspective;
        projet.info(
            "Navigation : Q / D barre, Z / S toile, Tab change de navire, clic droit pour tourner la caméra, N ou \
             Échap pour sortir.",
        );
    }
    // Sortie : les navires restent à l'eau, voiles serrées, barre au centre.
    if !edition.navigation && nav.active {
        nav.active = false;
        for e in &nav.bateaux {
            if let Ok((_, mut b)) = bateaux.get_mut(*e) {
                b.barre = 0.0;
                b.voilure = 0.0;
            }
        }
        if let Some((d, t, e)) = nav.camera_avant.take() {
            orbite.distance = d;
            orbite.tangage = t;
            orbite.elevation = e;
        }
        projet.info("Navigation terminée : les navires restent à l'eau, voiles serrées.");
    }
}

/// Barre et toile du navire piloté ; la caméra le suit.
#[allow(clippy::too_many_arguments)]
fn piloter(
    touches: Res<ButtonInput<KeyCode>>,
    manettes: Query<&Gamepad, With<mcf_vehicule::ManetteActive>>,
    fenetres: Query<&Window>,
    edition: Res<Edition>,
    temps: Res<Time>,
    zone: Res<ZoneVues>,
    mut nav: ResMut<Navigation>,
    mut orbite: ResMut<Orbite>,
    mut bateaux: Query<(&GlobalTransform, &mut Barre), With<Bateau>>,
    mut navires: Query<(&mut Navire, Option<&EtatNavigation>), With<Bateau>>,
    mut projet: ResMut<Projet>,
) {
    if !nav.active || nav.bateaux.is_empty() {
        return;
    }
    if edition.promenade {
        if let Ok((_, mut barre)) = bateaux.get_mut(nav.bateaux[nav.pilote]) {
            barre.barre = 0.0;
        }
        return;
    }
    // Sans focus, la barre revient au centre et aucun axe de manette ne reste actif.
    let commandes_actives = !zone.clavier_ui && fenetres.iter().any(|f| f.focused);
    let dt = temps.delta_secs();
    let manette = manettes
        .iter()
        .next()
        .map(mcf_navire::entree::CommandesManette::lire)
        .unwrap_or_default();
    // M : touche physique M en QWERTY, Semicolon (marquée M) en AZERTY.
    if commandes_actives
        && (touches.just_pressed(KeyCode::KeyM) || touches.just_pressed(KeyCode::Semicolon) || manette.expert)
    {
        nav.expert = !nav.expert;
        projet.info(if nav.expert {
            "Navigation experte : A / E bordent / choquent les voiles (touches AZERTY), le tableau montre ce que le réglage donne."
        } else {
            "Navigation simple : l'équipage règle les voiles tout seul."
        });
    }
    if commandes_actives && (touches.just_pressed(KeyCode::Tab) || manette.suivant) {
        let pilote = nav.pilote;
        if let Ok((_, mut b)) = bateaux.get_mut(nav.bateaux[pilote]) {
            b.barre = 0.0;
        }
        nav.pilote = (pilote + 1) % nav.bateaux.len();
    }
    let Ok((t, mut b)) = bateaux.get_mut(nav.bateaux[nav.pilote]) else {
        return;
    };
    if commandes_actives {
        let mut voulu = manette.barre;
        if touches.pressed(KeyCode::KeyA) {
            voulu -= 1.0;
        }
        if touches.pressed(KeyCode::KeyD) {
            voulu += 1.0;
        }
        // La barre se manœuvre (≈ 1,5 s de butée à butée), elle ne saute pas ; relâchée, elle revient au centre.
        b.barre += (voulu.clamp(-1.0, 1.0) - b.barre).clamp(-1.4 * dt, 1.4 * dt);
        b.voilure = (b.voilure + manette.toile * 0.35 * dt).clamp(0.0, 1.0);
        orbite.lacet -= manette.camera.x * 1.8 * dt;
        orbite.tangage = (orbite.tangage - manette.camera.y * 1.3 * dt).clamp(0.05, 1.55);
        if touches.pressed(KeyCode::KeyW) {
            b.voilure = (b.voilure + 0.35 * dt).min(1.0);
        }
        if touches.pressed(KeyCode::KeyS) {
            b.voilure = (b.voilure - 0.35 * dt).max(0.0);
        }
    } else {
        b.barre += (-b.barre).clamp(-1.4 * dt, 1.4 * dt);
    }
    b.reglage_auto = !nav.expert;
    // Mode expert : border (A, touche physique Q) ramène les voiles vers l'axe, choquer (E) les ouvre du côté sous
    // le vent ; au virement, le côté change avec le vent.
    if nav.expert && commandes_actives {
        let sens = (touches.pressed(KeyCode::KeyE) as i32 as f32
            - touches.pressed(KeyCode::KeyQ) as i32 as f32
            + manette.reglage)
            .clamp(-1.0, 1.0);
        if sens != 0.0
            && let Ok((mut navire, Some(etat))) = navires.get_mut(nav.bateaux[nav.pilote])
        {
            let (_, rotation, _) = t.to_scale_rotation_translation();
            let mut vent = rotation.inverse() * etat.vent_apparent;
            vent.y = 0.0;
            for v in &mut navire.voiles {
                let cote = mcf_navire::voile::reglage_optimal(v, vent).signum();
                let borne = v.bornes();
                let r = v.reglage_deg + cote * sens * MANOEUVRE_DEG_S * dt;
                // Border s'arrête dans l'axe : on ne passe pas de l'autre bord sans virer.
                v.reglage_deg = if sens < 0.0 && r * cote < 0.0 {
                    0.0
                } else {
                    r.clamp(-borne, borne)
                };
            }
        }
    }
    // Suivi souple : la caméra ne tremble pas avec la houle.
    let k = (dt * 4.0).min(1.0);
    orbite.cible = orbite.cible.lerp(t.translation(), k);
    orbite.elevation = 5.0;
}

/// Rose des vents vue du dessus, l'étrave en haut : flèches qui viennent d'où souffle le vent (rouge : vent
/// apparent, celui des voiles ; bleu : vent réel). Vents dans le repère du navire (avant +X, tribord +Z).
fn rose_des_vents(ui: &mut egui::Ui, apparent: Vec3, reel: Vec3) {
    let cote = 110.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(cote, cote), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let c = rect.center();
    let r = cote * 0.45;
    p.circle_stroke(c, r, egui::Stroke::new(1.0, egui::Color32::from_gray(110)));
    // Le navire, étrave vers le haut.
    let coque = [
        c + egui::vec2(0.0, -r * 0.45),
        c + egui::vec2(r * 0.14, r * 0.05),
        c + egui::vec2(r * 0.11, r * 0.35),
        c + egui::vec2(-r * 0.11, r * 0.35),
        c + egui::vec2(-r * 0.14, r * 0.05),
    ];
    p.add(egui::Shape::convex_polygon(
        coque.to_vec(),
        egui::Color32::from_rgb(150, 110, 70),
        egui::Stroke::NONE,
    ));
    // Écran : haut = avant (+X), droite = tribord (+Z).
    let ecran = |v: Vec3| egui::vec2(v.z, -v.x);
    for (vent, couleur, epaisseur) in [
        (reel, egui::Color32::from_rgb(110, 160, 235), 2.0),
        (apparent, egui::Color32::from_rgb(235, 70, 50), 3.0),
    ] {
        let d = ecran(Vec3::new(vent.x, 0.0, vent.z));
        if d.length() < 0.2 {
            continue;
        }
        let u = d / d.length();
        // Du bord (d'où vient le vent) vers le navire.
        let depart = c - u * r;
        let arrivee = c - u * r * 0.45;
        p.arrow(depart, arrivee - depart, egui::Stroke::new(epaisseur, couleur));
    }
    p.text(
        rect.left_top(),
        egui::Align2::LEFT_TOP,
        "vent",
        egui::FontId::proportional(11.0),
        egui::Color32::from_gray(170),
    );
}

fn nom_allure(a: Allure) -> &'static str {
    match a {
        Allure::BoutAuVent => "bout au vent",
        Allure::Pres => "près",
        Allure::Travers => "travers",
        Allure::Largue => "largue",
        Allure::VentArriere => "vent arrière",
    }
}

/// Tableau de bord du navire piloté.
pub fn tableau(
    mut contexts: EguiContexts,
    mut volume: ResMut<mcf_core::son_mobilite::VolumeMobilite>,
    nav: Res<Navigation>,
    edition: Res<Edition>,
    zone: Res<ZoneVues>,
    bateaux: Query<(
        &Bateau,
        &Barre,
        Option<&EtatNavigation>,
        Option<&Navire>,
        &GlobalTransform,
    )>,
) -> Result {
    if !nav.active {
        return Ok(());
    }
    let Some(Ok((bateau, barre, etat, navire, gt))) = nav.bateaux.get(nav.pilote).map(|e| bateaux.get(*e))
    else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    egui::Window::new("⛵ Navigation")
        .default_pos(egui::pos2(
            zone.rect.min.x + 12.0,
            (zone.rect.max.y - 520.0).max(zone.rect.min.y + 12.0),
        ))
        .max_height((zone.rect.height() - 24.0).max(160.0))
        .vscroll(true)
        .resizable(false)
        .collapsible(true)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.strong(bateau.0);
                ui.label(if nav.expert {
                    "· mode expert (M)"
                } else {
                    "· mode simple (M)"
                });
            });
            ui.label(if edition.promenade {
                "À pied sur le pont · P / Échap : reprendre le poste"
            } else {
                "P : quitter le poste arrière et marcher sur le pont"
            });
            match etat {
                Some(e) => {
                    let (_, rotation, _) = gt.to_scale_rotation_translation();
                    rose_des_vents(
                        ui,
                        rotation.inverse() * e.vent_apparent,
                        rotation.inverse() * e.vent_reel,
                    );
                    ui.label(format!("Vitesse : {:.1} nœuds", e.vitesse_noeuds));
                    ui.label(format!(
                        "Allure : {} (vent à {:.0}°)",
                        nom_allure(e.allure),
                        e.angle_vent_deg
                    ));
                    ui.label(format!(
                        "Vent : {:.0} nœuds · gîte {:.0}°",
                        e.vent_reel.length() * 1.943_844,
                        e.gite_deg
                    ));
                }
                None => {
                    ui.label("Mise à l'eau…");
                }
            }
            ui.label(format!(
                "Toile : {:.0} % · barre : {:+.0} %",
                barre.voilure * 100.0,
                barre.barre * 100.0
            ));
            if let (true, Some(n), Some(e)) = (nav.expert, navire, etat) {
                let (_, rotation, _) = gt.to_scale_rotation_translation();
                let mut vent = rotation.inverse() * e.vent_apparent;
                vent.y = 0.0;
                ui.separator();
                for v in &n.voiles {
                    let q = qualite_reglage(v, vent);
                    let couleur = if v.faseyement > 0.5 {
                        egui::Color32::from_rgb(230, 120, 90)
                    } else if q > 0.85 {
                        egui::Color32::from_rgb(120, 210, 130)
                    } else {
                        egui::Color32::from_rgb(230, 200, 100)
                    };
                    let etat_voile = if v.faseyement > 0.5 { " · fasèye" } else { "" };
                    ui.colored_label(
                        couleur,
                        format!(
                            "{} : {:+.0}° · {:.0} %{etat_voile}",
                            v.nom,
                            v.reglage_deg,
                            q * 100.0
                        ),
                    );
                }
                ui.small("A border · E choquer (vert : bien réglée)");
            }
            ui.small("Rouge : vent apparent (celui des voiles) · bleu : vent réel");
            crate::theme::curseur(ui, "Volume", &mut volume.0, 0.0..=1.0, "", false)
                .on_hover_text("Volume du véhicule.");
            ui.small("Manette : stick gauche barre · RT / LT toile · stick droit caméra");
            ui.small("A navire suivant · Y simple / expert · LB / RB border / choquer · B sortir");
            ui.small(
                "Q / D barre · Z / S toile · M simple / expert · Tab navire suivant · N ou Échap : sortir",
            );
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pas_d_eau_sur_une_carte_seche() {
        let mut c = Carte::nouvelle(mcf_carte::Manifeste::nouveau("seche", 512.0)).expect("carte");
        // Niveau très bas : le terrain plat est partout au-dessus.
        assert!(chercher_eau(&mut c, -100.0, [0.0, 0.0], 300.0).is_none());
    }

    #[test]
    fn une_carte_noyee_donne_de_l_eau_au_point_vise() {
        let mut c = Carte::nouvelle(mcf_carte::Manifeste::nouveau("noyee", 512.0)).expect("carte");
        let p = chercher_eau(&mut c, 100.0, [0.0, 0.0], 300.0).expect("eau");
        assert_eq!(p, [0.0, 0.0]);
    }

    #[test]
    fn l_etrave_pointe_vers_l_avant_du_depart() {
        for avant in [Vec2::X, Vec2::NEG_Y, Vec2::new(-0.6, 0.8)] {
            let etrave = cap_etrave(avant) * Vec3::X;
            assert!(etrave.xz().distance(avant) < 1e-5, "{avant:?} → {etrave:?}");
        }
    }

    #[test]
    fn le_cap_pointe_l_avant_vers_la_direction_choisie() {
        // Convention du calcul : +X tourné de −a pointe vers (cos a, sin a).
        let a = 0.7_f32;
        let v = Quat::from_rotation_y(-a) * Vec3::X;
        assert!(
            (v.x - ops::cos(a)).abs() < 1e-5 && (v.z - ops::sin(a)).abs() < 1e-5,
            "{v}"
        );
    }

    #[test]
    fn les_modeles_des_navires_sont_presents() {
        for (_, fichier) in NAVIRES {
            assert!(
                dossier_assets().join("bateaux").join(fichier).is_file(),
                "{fichier}"
            );
        }
    }
}

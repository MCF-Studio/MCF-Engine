//! Météo dans l'éditeur (`mcf_meteo`, contribution de Panics78390) : pluie, neige, vent, sol mouillé / flaques /
//! neige au sol et océan, visibles dans la vue 3D et en promenade.
//!
//! - Panneau « ☁ Météo » (barre du haut) : préréglages, durée de transition, état courant.
//! - Raccourcis : F5 Clair, F6 Nuageux, F7 Pluie, F8 Tempête, F9 Neige.
//! - Force de la tempête (curseur du panneau, 0 = petite tempête, 1 = très grosse tempête) : elle règle le vent et
//!   le fetch, et la mer suit le vent (Hs ≈ 4,9 m à 0, 11,5 m à 1, voir `EtatMeteo::tempete`).
//! - Variable d'environnement `MCF_METEO` (clair, nuageux, pluie, tempete, neige) : météo dès le lancement, sans
//!   transition (démonstrations, captures par le pilotage `--remote`) ; `MCF_FORCE_TEMPETE` (0 à 1) : force de la
//!   tempête.
//! - Nuages volumétriques (`McfNuagesPlugin`) et leur ombre au sol : posés sur la caméra 3D seule
//!   (`NuagesVolumetriques`, voir `camera`), couverture selon l'état météo (quelques cumulus par temps clair, ciel couvert en tempête).
//! - La pluie et l'océan ne sont dessinés que par la caméra 3D (couche `COUCHE_3D`), jamais dans le Plan.
//! - Les matériaux texturés de la 3D (`textures::Surfaces`) sont remplacés par leur version météo
//!   (`MateriauMeteo` : mouillé, flaques, neige) au moment où une entité les reçoit.
//! - L'océan suit le niveau d'eau de la carte (`Manifeste::niveau_eau_m`) ; pas de niveau, pas d'océan.
//! - Neige d'altitude : le réglage `neige` de `vegetation.json` est recopié dans `NeigeAltitudeRendu` ; le shader
//!   du terrain prend le plus fort de cette neige et de la neige météo.
//! - Vagues de bord, écume et sable mouillé du rivage : le fond est le terrain de la carte, copié par fenêtres de
//!   2 km autour de la caméra 3D (`SourceFond`), recopiées quand la caméra s'éloigne ou que le terrain change.
//!
//! Rien ici n'écrit dans la carte : la météo est un réglage de visualisation, pas une donnée du document.

use std::collections::HashMap;

use bevy::{camera::visibility::RenderLayers, light::light_consts::lux, prelude::*};
use bevy_egui::{EguiContexts, egui};
use mcf_ambiance::cycle::{
    EtatCycle, ReglagesCycle,
    lumiere::ReglagesLumiereCycle,
    rendu::{LuneDuCycle, SoleilDuCycle},
};
use mcf_meteo::{
    ChangerMeteo, EtatMeteo, McfMateriauMeteoPlugin, McfMeteoPlugin, McfNuagesPlugin, McfOceanPlugin,
    McfPrecipitationsPlugin, NeigeAltitudeRendu, Ocean, PresetMeteo, ReglageNeigeAltitude, SurfacesMeteo,
    TransitionMeteo,
    abris::CarteAbris,
    etat::FORCE_TEMPETE_DEFAUT,
    houle::{periode_pic, pic_jonswap},
    materiau_meteo::{MateriauMeteo, materiau_meteo},
    ocean::SurfaceOcean,
    precipitations::MateriauPrecipitations,
};

use super::{
    COUCHE_3D, Projet, ZoneVues,
    notifications::{Niveau, Notifications},
    textures::Surfaces,
};

/// Raccourcis des préréglages.
const TOUCHES: [(KeyCode, PresetMeteo); 5] = [
    (KeyCode::F5, PresetMeteo::Clair),
    (KeyCode::F6, PresetMeteo::Nuageux),
    (KeyCode::F7, PresetMeteo::Pluie),
    (KeyCode::F8, PresetMeteo::Tempete),
    (KeyCode::F9, PresetMeteo::Neige),
];

/// État du panneau météo.
#[derive(Resource, Debug, Clone)]
pub struct PanneauMeteo {
    /// Fenêtre ouverte.
    pub ouvert: bool,
    /// Durée des transitions demandées (s).
    pub duree_s: f32,
    /// Dernier préréglage demandé.
    pub actuel: PresetMeteo,
    /// Force de la tempête appliquée par le préréglage Tempête, `[0, 1]`.
    pub force_tempete: f32,
}

impl Default for PanneauMeteo {
    fn default() -> Self {
        Self {
            ouvert: false,
            duree_s: 5.0,
            actuel: PresetMeteo::Clair,
            force_tempete: FORCE_TEMPETE_DEFAUT,
        }
    }
}

/// Version météo de chaque matériau texturé de la 3D (clé : le `StandardMaterial` d'origine).
#[derive(Resource, Default)]
struct MateriauxMeteo(HashMap<AssetId<StandardMaterial>, Handle<MateriauMeteo>>);

pub struct MeteoPlugin;

impl Plugin for MeteoPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            McfMeteoPlugin,
            McfPrecipitationsPlugin,
            McfMateriauMeteoPlugin,
            mcf_meteo::McfTracesPlugin,
            McfOceanPlugin,
            McfNuagesPlugin,
        ))
        .init_resource::<PanneauMeteo>()
        .init_resource::<MateriauxMeteo>()
        .init_resource::<NeigeAltitudeRendu>()
        .add_systems(
            OnEnter(crate::moteur::Module::Carte),
            (preparer_materiaux, meteo_de_depart).in_set(crate::moteur::Preparation::Principale),
        )
        .add_systems(
            Update,
            (
                touches,
                couche_3d,
                synchroniser_ocean,
                synchroniser_neige_altitude,
                soleil,
                brancher_materiaux,
                rafraichir_materiaux,
                fond_rivage,
                embruns_camera,
            )
                .in_set(crate::moteur::CARTE),
        );
    }
}

/// `MCF_METEO` : préréglage appliqué au lancement.
fn meteo_de_depart(
    mut panneau: ResMut<PanneauMeteo>,
    mut demandes: MessageWriter<ChangerMeteo>,
    mut notifications: ResMut<Notifications>,
) {
    let Ok(v) = std::env::var("MCF_METEO") else {
        return;
    };
    let v = v.trim().to_lowercase();
    let Some(p) = PresetMeteo::TOUS
        .into_iter()
        .find(|p| p.nom().to_lowercase().replace('ê', "e") == v.replace('ê', "e"))
    else {
        notifications.pousser(
            Niveau::Attention,
            "MCF_METEO inconnue",
            format!("« {v} » : clair, nuageux, pluie, tempete ou neige."),
        );
        return;
    };
    if let Some(f) = std::env::var("MCF_FORCE_TEMPETE")
        .ok()
        .and_then(|f| f.trim().replace(',', ".").parse::<f32>().ok())
        .filter(|f| f.is_finite())
    {
        panneau.force_tempete = f.clamp(0.0, 1.0);
    }
    let duree = panneau.duree_s;
    panneau.duree_s = 0.0;
    changer(p, &mut panneau, &mut demandes, &mut notifications);
    panneau.duree_s = duree;
}

/// Demande une transition vers `preset` et la signale.
pub fn changer(
    preset: PresetMeteo,
    panneau: &mut PanneauMeteo,
    demandes: &mut MessageWriter<ChangerMeteo>,
    notifications: &mut Notifications,
) {
    panneau.actuel = preset;
    demandes.write(ChangerMeteo {
        cible: etat_du_preset(preset, panneau.force_tempete),
        duree_s: panneau.duree_s,
    });
    notifications.pousser(
        Niveau::Info,
        format!("{} {}", icone(preset), preset.nom()),
        if panneau.duree_s < 0.5 {
            "Météo appliquée immédiatement.".to_string()
        } else {
            format!("Transition météo sur {:.0} s.", panneau.duree_s)
        },
    );
}

/// État visé par un préréglage : la tempête prend la force réglée dans le panneau.
pub fn etat_du_preset(preset: PresetMeteo, force_tempete: f32) -> EtatMeteo {
    match preset {
        PresetMeteo::Tempete => EtatMeteo::tempete(force_tempete),
        p => p.etat(),
    }
}

/// Icône d'un préréglage.
pub const fn icone(p: PresetMeteo) -> &'static str {
    match p {
        PresetMeteo::Clair => "☀",
        PresetMeteo::Nuageux => "⛅",
        PresetMeteo::Pluie => "☔",
        PresetMeteo::Tempete => "🌊",
        PresetMeteo::Neige => "❄",
    }
}

fn touches(
    clavier: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    mut panneau: ResMut<PanneauMeteo>,
    mut demandes: MessageWriter<ChangerMeteo>,
    mut notifications: ResMut<Notifications>,
) {
    if zone.clavier_ui {
        return;
    }
    for (touche, preset) in TOUCHES {
        if clavier.just_pressed(touche) {
            changer(preset, &mut panneau, &mut demandes, &mut notifications);
        }
    }
}

/// Pluie, neige, océan et embruns : seulement dans la vue 3D.
#[allow(clippy::type_complexity)]
fn couche_3d(
    mut commands: Commands,
    nouveaux: Query<
        Entity,
        Or<(
            Added<SurfaceOcean>,
            Added<MeshMaterial3d<MateriauPrecipitations>>,
            Added<MeshMaterial3d<mcf_meteo::embruns::MateriauEmbruns>>,
        )>,
    >,
) {
    for e in &nouveaux {
        commands.entity(e).insert(RenderLayers::layer(COUCHE_3D));
    }
}

/// Embruns (vagues de bord qui cassent, crêtes arrachées par le vent de tempête) autour de la caméra 3D.
fn embruns_camera(
    mut commands: Commands,
    cameras: Query<Entity, (With<mcf_meteo::CameraMeteo>, Without<mcf_meteo::EmbrunsVagues>)>,
) {
    for e in &cameras {
        commands.entity(e).insert(mcf_meteo::EmbrunsVagues);
    }
}

/// Niveau et visibilité de l'océan selon le niveau d'eau de la carte.
fn synchroniser_ocean(
    projet: Res<Projet>,
    mut ocean: ResMut<Ocean>,
    mut surfaces: Query<&mut Visibility, With<SurfaceOcean>>,
) {
    let niveau = projet.carte.manifeste.niveau_eau_m;
    if let Some(n) = niveau
        && ocean.niveau != n as f32
    {
        ocean.niveau = n as f32;
    }
    let voulue = if niveau.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut v in &mut surfaces {
        v.set_if_neq(voulue);
    }
}

/// Neige d'altitude de la carte (`vegetation.json`, champ `neige`) recopiée pour le shader du terrain.
fn synchroniser_neige_altitude(projet: Res<Projet>, mut rendu: ResMut<NeigeAltitudeRendu>) {
    let voulue = NeigeAltitudeRendu(projet.carte.vegetation.neige.map(|n| ReglageNeigeAltitude {
        altitude_debut_m: n.altitude_debut_m,
        fondu_m: n.fondu_m,
        pente_max: n.pente_max,
    }));
    rendu.set_if_neq(voulue);
}

/// Le soleil faiblit sous les nuages (l'exposition de la caméra ne suit pas la météo : la scène s'assombrit).
/// Les forces du soleil et de la lune du cycle jour / nuit (`ReglagesLumiereCycle`) suivent aussi : le cycle les
/// applique quand il est actif. Les lumières du cycle (`SoleilDuCycle`, `LuneDuCycle`) ne sont jamais écrites ici.
#[allow(clippy::type_complexity)]
fn soleil(
    etat: Res<EtatMeteo>,
    mut reglages: ResMut<ReglagesLumiereCycle>,
    mut soleils: Query<&mut DirectionalLight, (Without<SoleilDuCycle>, Without<LuneDuCycle>)>,
) {
    if !etat.is_changed() {
        return;
    }
    let facteur = 0.12 + 0.88 * etat.intensite_soleil.clamp(0.0, 1.0);
    let voulue = lux::RAW_SUNLIGHT * facteur;
    let lune = ReglagesLumiereCycle::default().lune_lux * facteur;
    if (reglages.soleil_lux - voulue).abs() > 1.0 || (reglages.lune_lux - lune).abs() > 0.01 {
        reglages.soleil_lux = voulue;
        reglages.lune_lux = lune;
    }
    for mut s in &mut soleils {
        if (s.illuminance - voulue).abs() > 1.0 {
            s.illuminance = voulue;
        }
    }
}

/// `(porosité, réception des flaques)` de chaque surface : 1 = terre, 0 = verre ; les murs ne gardent pas de flaques.
fn proprietes(s: &Surfaces) -> [(&Handle<StandardMaterial>, f32, f32); 6] {
    [
        (&s.herbe, 0.9, 0.7),
        (&s.terre, 1.0, 1.0),
        (&s.asphalte, 0.6, 1.0),
        (&s.trottoir, 0.5, 0.9),
        (&s.facade, 0.4, 0.0),
        (&s.toit, 0.3, 0.6),
    ]
}

fn preparer_materiaux(
    surfaces: Res<Surfaces>,
    standards: Res<Assets<StandardMaterial>>,
    mut meteo: ResMut<Assets<MateriauMeteo>>,
    carte: Res<CarteAbris>,
    mut table: ResMut<MateriauxMeteo>,
) {
    for (h, porosite, flaques) in proprietes(&surfaces) {
        let Some(base) = standards.get(h) else {
            warn!("matériau de surface absent : pas de version météo");
            continue;
        };
        let mut materiau = materiau_meteo(base.clone(), porosite, flaques, &carte);
        // Le fond marin est une propriété du sol, jamais déduite de l'altitude d'un objet.
        materiau.extension.marin.w = f32::from(
            h == &surfaces.herbe
                || h == &surfaces.terre
                || h == &surfaces.asphalte
                || h == &surfaces.trottoir,
        );
        let m = meteo.add(materiau);
        table.0.insert(h.id(), m);
    }
}

/// Remplace les matériaux texturés de la 3D par leur version météo dès qu'une entité les reçoit.
fn brancher_materiaux(
    mut commands: Commands,
    table: Res<MateriauxMeteo>,
    entites: Query<(Entity, &MeshMaterial3d<StandardMaterial>), Changed<MeshMaterial3d<StandardMaterial>>>,
) {
    for (e, m) in &entites {
        if let Some(meteo) = table.0.get(&m.0.id()) {
            commands
                .entity(e)
                .try_remove::<MeshMaterial3d<StandardMaterial>>()
                .try_insert(MeshMaterial3d(meteo.clone()));
        }
    }
}

/// Un matériau d'origine modifié (mipmaps calculées après chargement, voir `textures`) : sa version météo reprend
/// ses réglages et refait son groupe de liaison.
fn rafraichir_materiaux(
    mut evenements: MessageReader<AssetEvent<StandardMaterial>>,
    table: Res<MateriauxMeteo>,
    standards: Res<Assets<StandardMaterial>>,
    mut meteo: ResMut<Assets<MateriauMeteo>>,
) {
    for ev in evenements.read() {
        if let AssetEvent::Modified { id } = ev
            && let Some(h) = table.0.get(id)
            && let Some(base) = standards.get(*id)
            && let Some(mut m) = meteo.get_mut(h)
        {
            m.base = base.clone();
        }
    }
}

/// Fenêtre « Météo » (ouverte depuis la barre du haut), avec la section « Heure du jour » (`super::heure`).
#[allow(clippy::too_many_arguments)]
pub fn fenetre(
    mut contexts: EguiContexts,
    mut panneau: ResMut<PanneauMeteo>,
    mut heure: ResMut<super::heure::PanneauHeure>,
    cycle: Res<ReglagesCycle>,
    etat_cycle: Option<Res<EtatCycle>>,
    etat: Res<EtatMeteo>,
    transition: Res<TransitionMeteo>,
    surfaces: Res<SurfacesMeteo>,
    ocean: Res<Ocean>,
    projet: Res<Projet>,
    mut demandes: MessageWriter<ChangerMeteo>,
    mut notifications: ResMut<Notifications>,
) -> Result {
    if !panneau.ouvert {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let mut ouvert = true;
    egui::Window::new("☁ Météo")
        .open(&mut ouvert)
        .resizable(false)
        .collapsible(true)
        .default_width(300.0)
        .default_pos([420.0, 80.0])
        .show(ctx, |ui| {
            // Sur une copie : le panneau ne passe pour « changé » que si une valeur change vraiment (pas à chaque
            // image où la fenêtre est ouverte).
            let mut copie = heure.clone();
            super::heure::section(ui, &mut copie, &cycle, etat_cycle.as_deref());
            if copie != *heure {
                *heure = copie;
            }
            ui.separator();
            ui.label(egui::RichText::new("Préréglages").strong());
            ui.horizontal_wrapped(|ui| {
                for (touche, p) in TOUCHES {
                    let actif = panneau.actuel == p;
                    let texte = egui::RichText::new(format!("{} {}", icone(p), p.nom())).size(15.0);
                    if ui
                        .add(egui::Button::selectable(actif, texte))
                        .on_hover_text(format!("{touche:?}"))
                        .clicked()
                    {
                        changer(p, &mut panneau, &mut demandes, &mut notifications);
                    }
                }
            });
            let curseur = crate::theme::curseur_options(
                ui,
                "Tempête",
                &mut panneau.force_tempete,
                0.0..=1.0,
                "",
                crate::theme::OptionsCurseur { decimales: Some(2), valider_a_la_fin: true, ..Default::default() },
            )
            .on_hover_text(
                "Force de la tempête. 0 : petite tempête (Beaufort 8, 19 m/s, Hs ≈ 5 m) ; 1 : très grosse tempête (Beaufort 11, 29 m/s, Hs ≈ 11,5 m, creux de plus de 10 m). Règle le vent et le fetch : la mer suit le vent. Lâcher le curseur applique la tempête.",
            );
            // Appliquée au lâcher (ou au clavier) : pas une transition par image pendant le glissement.
            if curseur.drag_stopped() || (curseur.changed() && !curseur.dragged()) {
                changer(PresetMeteo::Tempete, &mut panneau, &mut demandes, &mut notifications);
            }
            crate::theme::curseur_options(
                ui,
                "Transition",
                &mut panneau.duree_s,
                0.0..=60.0,
                "s",
                crate::theme::OptionsCurseur { decimales: Some(0), ..Default::default() },
            );
            if transition.en_cours() {
                ui.add(
                    egui::ProgressBar::new(transition.avancement())
                        .desired_height(6.0)
                        .text(egui::RichText::new("transition…").small()),
                );
            }
            ui.separator();
            egui::Grid::new("meteo_etat")
                .num_columns(2)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    let ligne = |ui: &mut egui::Ui, nom: &str, valeur: String| {
                        ui.label(egui::RichText::new(nom).weak());
                        ui.monospace(valeur);
                        ui.end_row();
                    };
                    ligne(ui, "Température", format!("{:.1} °C", etat.temperature_c));
                    ligne(
                        ui,
                        "Vent",
                        format!(
                            "{:.1} m/s vers {:.0}° (Beaufort {:.1})",
                            etat.vent_vitesse,
                            etat.vent_angle_deg,
                            etat.beaufort()
                        ),
                    );
                    let (longueur, hs) = pic_jonswap(etat.vent_vitesse, etat.fetch_km);
                    ligne(
                        ui,
                        "Mer du vent",
                        format!(
                            "Hs {hs:.1} m · période {:.0} s · {longueur:.0} m",
                            periode_pic(etat.vent_vitesse, etat.fetch_km)
                        ),
                    );
                    if etat.force_tempete > 0.0 {
                        ligne(ui, "Tempête", format!("force {:.2}", etat.force_tempete));
                    }
                    ligne(ui, "Pluie", pourcent(etat.pluie()));
                    ligne(ui, "Neige", pourcent(etat.neige()));
                    ligne(ui, "Soleil", pourcent(etat.intensite_soleil));
                    ligne(ui, "Sol mouillé", pourcent(surfaces.mouillage));
                    ligne(ui, "Flaques", pourcent(surfaces.flaques));
                    ligne(ui, "Neige au sol", pourcent(surfaces.neige));
                    match projet.carte.manifeste.niveau_eau_m {
                        Some(n) => ligne(
                            ui,
                            "Océan",
                            format!(
                                "{n:.1} m · houle {:+.2} m",
                                ocean.hauteur(0.0, 0.0) - ocean.niveau
                            ),
                        ),
                        None => ligne(ui, "Océan", "aucun (pas de niveau d'eau)".into()),
                    }
                });
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Visible dans la vue 3D et en promenade (P). L'océan suit le niveau d'eau de la carte \
                     (étape 1). Le sol se mouille puis forme des flaques : comptez une minute sous la pluie.",
                )
                .small()
                .weak(),
            );
        });
    if !ouvert {
        panneau.ouvert = false;
    }
    Ok(())
}

fn pourcent(v: f32) -> String {
    format!("{:>3.0} %", v.clamp(0.0, 1.0) * 100.0)
}

/// Demi-côté de la fenêtre de terrain donnée au rivage (m) : sa grille couvre 512 m autour de la caméra.
const DEMI_FENETRE_FOND_M: f32 = 1000.0;
/// La fenêtre est recopiée quand la caméra s'éloigne de plus de cette distance de son centre (m).
const RECENTRAGE_FOND_M: f32 = 600.0;

/// Copie d'une fenêtre carrée du terrain final (fonction pure, partagée avec une tâche de fond ou la physique) :
/// bilinéaire, bornée à la fenêtre. Sert au rivage (`SourceFond`). Le sol des véhicules vient de `mcf_monde`.
pub(super) struct FenetreFond {
    origine: Vec2,
    pas: f32,
    n: usize,
    h: Vec<f32>,
}

impl FenetreFond {
    /// Copie le terrain autour de `centre` sur `demi` mètres de part et d'autre, au pas du relief.
    pub(super) fn copier(terrain: &mcf_carte::relief::Relief, centre: Vec2, demi: f32) -> Self {
        let pas = (terrain.resolution as f32).max(1.0);
        let n = ((2.0 * demi / pas) as usize + 1).clamp(2, 2048);
        let origine = centre - Vec2::splat(demi);
        let mut h = Vec::with_capacity(n * n);
        for k in 0..n {
            for i in 0..n {
                let p = origine + Vec2::new(i as f32, k as f32) * pas;
                h.push(terrain.hauteur([f64::from(p.x), f64::from(p.y)]) as f32);
            }
        }
        Self { origine, pas, n, h }
    }

    pub(super) fn hauteur(&self, x: f32, z: f32) -> f32 {
        let f =
            ((Vec2::new(x, z) - self.origine) / self.pas).clamp(Vec2::ZERO, Vec2::splat((self.n - 1) as f32));
        let (i, k) = ((f.x as usize).min(self.n - 2), (f.y as usize).min(self.n - 2));
        let (tx, tz) = (f.x - i as f32, f.y - k as f32);
        let g = |a: usize, b: usize| self.h[b * self.n + a];
        let a = g(i, k) + (g(i + 1, k) - g(i, k)) * tx;
        let b = g(i, k + 1) + (g(i + 1, k + 1) - g(i, k + 1)) * tx;
        a + (b - a) * tz
    }
}

/// Donne au rivage la forme du fond autour de la caméra 3D (sans niveau d'eau : rien). Au plus toutes les 2 s :
/// pendant un coup de pinceau, le rivage ne se reconstruit pas à chaque image.
fn fond_rivage(
    mut commandes: Commands,
    temps: Res<Time>,
    mut projet: ResMut<Projet>,
    cameras: Query<&GlobalTransform, With<mcf_meteo::CameraMeteo>>,
    mut etat: Local<Option<(Vec2, mcf_carte::Revisions, f32)>>,
) {
    if projet.carte.manifeste.niveau_eau_m.is_none() {
        if etat.take().is_some() {
            commandes.remove_resource::<mcf_meteo::SourceFond>();
        }
        return;
    }
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    let oeil = camera.translation().xz();
    let maintenant = temps.elapsed_secs();
    let revisions = projet.carte.revisions;
    let a_faire = match *etat {
        None => true,
        Some((centre, r, quand)) => {
            maintenant - quand > 2.0 && (centre.distance(oeil) > RECENTRAGE_FOND_M || r != revisions)
        }
    };
    if !a_faire {
        return;
    }
    // Lire les dérivés ne modifie pas le projet.
    let terrain = &projet.bypass_change_detection().carte.derive().terrain;
    let fenetre = std::sync::Arc::new(FenetreFond::copier(terrain, oeil, DEMI_FENETRE_FOND_M));
    commandes.insert_resource(mcf_meteo::SourceFond::new(move |x, z| fenetre.hauteur(x, z)));
    *etat = Some((oeil, revisions, maintenant));
}

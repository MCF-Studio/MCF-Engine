//! **MCF Engine** : une seule fenêtre, un onglet par module (Carte, Scènes, Interfaces).
//!
//! Chaque module garde son état (document ouvert, sélection, historique, caméra) quand on change d'onglet :
//! - ses systèmes sont rangés dans [`DansModule`] et ne tournent que lorsque son onglet est ouvert ;
//! - sa préparation (l'ancien `Startup`) est rangée dans [`Preparation`] et ne tourne qu'à la **première**
//!   ouverture de l'onglet (ouvrir le moteur sur la Carte ne charge ni les scènes ni les interfaces) ;
//! - ses entités racines sont étiquetées [`DuModule`] dès leur création ; en quittant l'onglet, elles sont masquées
//!   et ses caméras éteintes, puis rétablies telles qu'elles étaient au retour ([`EnSommeil`]). La lumière ambiante
//!   (ressource globale) est mise de côté de la même façon.
//!
//! Le moteur fournit ce qui est commun : la fenêtre, egui (polices, style, caméra d'interface au-dessus de tout) et
//! la barre d'onglets. Un module dessine son interface dans [`zone`], le reste de la fenêtre sous la barre.

use std::collections::{HashMap, HashSet};

use bevy::{
    camera::{CameraOutputMode, visibility::RenderLayers},
    ecs::schedule::ScheduleLabel,
    prelude::*,
    render::render_resource::BlendState,
    window::PrimaryWindow,
};
use bevy_egui::{
    EguiContexts, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext, egui,
};

/// Les modules du moteur, dans l'ordre des onglets.
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Module {
    /// Conception de carte 2D ↔ 3D.
    #[default]
    Carte,
    /// Gestionnaire de scènes.
    Scenes,
    /// Éditeur d'interfaces du jeu.
    Interfaces,
}

impl Module {
    /// Tous les modules, dans l'ordre des onglets.
    pub const TOUS: [Module; 3] = [Module::Carte, Module::Scenes, Module::Interfaces];

    /// Nom de l'onglet.
    pub fn nom(self) -> &'static str {
        match self {
            Module::Carte => "Carte",
            Module::Scenes => "Scènes",
            Module::Interfaces => "Interfaces",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Module::Carte => "Conception de carte : relief, routes, quartiers, bâti — plan 2D et 3D",
            Module::Scenes => "Scènes du jeu : hiérarchie, inspecteur, modèles, prefabs",
            Module::Interfaces => "Interfaces du jeu : menus, HUD, contrôles",
        }
    }
}

/// Systèmes d'un module : ils ne tournent que lorsque son onglet est ouvert.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DansModule(pub Module);

/// Raccourcis pour `.in_set(…)`.
pub const CARTE: DansModule = DansModule(Module::Carte);
pub const SCENES: DansModule = DansModule(Module::Scenes);
pub const INTERFACES: DansModule = DansModule(Module::Interfaces);

/// Préparation d'un module, dans `OnEnter(module)` : ne tourne qu'à la première ouverture de son onglet. `Avant`
/// remplace `PreStartup`, `Principale` remplace `Startup`.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preparation {
    Avant,
    Principale,
}

/// Entité racine créée par un module (posée automatiquement à la fin de chaque image).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuModule(pub Module);

/// Entité du moteur lui-même : jamais rattachée à un module, jamais masquée.
#[derive(Component, Debug, Default)]
pub struct Commun;

/// État d'une entité de module masquée parce que son onglet est fermé : ce qu'il faut rétablir au retour.
#[derive(Component, Debug)]
pub struct EnSommeil {
    visibilite: Option<Visibility>,
    camera_active: Option<bool>,
}

/// Modules déjà préparés.
#[derive(Resource, Debug, Default)]
struct Ouverts(HashSet<Module>);

/// Lumière ambiante de chaque module fermé (ressource globale, propre à chacun).
#[derive(Resource, Debug, Default)]
struct Ambiances(HashMap<Module, GlobalAmbientLight>);

/// Rectangle laissé aux modules sous la barre d'onglets (pixels logiques egui).
#[derive(Clone, Copy)]
struct ZoneModule(egui::Rect);

fn id_zone() -> egui::Id {
    egui::Id::new("mcf_moteur_zone_module")
}

/// Rectangle où un module dessine son interface : la fenêtre moins la barre d'onglets.
pub fn zone(ctx: &egui::Context) -> egui::Rect {
    ctx.data(|d| d.get_temp::<ZoneModule>(id_zone()))
        .map_or_else(|| ctx.viewport_rect(), |z| z.0)
}

/// Tout ce que le moteur apporte, sans fenêtre ni rendu (testable seul) : états, ensembles, sommeil des modules.
pub struct NoyauMoteurPlugin {
    /// Onglet ouvert au lancement.
    pub module: Module,
}

impl Plugin for NoyauMoteurPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<bevy::state::app::StatesPlugin>() {
            app.add_plugins(bevy::state::app::StatesPlugin);
        }
        app.insert_state(self.module)
            .init_resource::<Ouverts>()
            .init_resource::<Ambiances>()
            .add_systems(Last, etiqueter);
        for m in Module::TOUS {
            for schedule in [
                PreUpdate.intern(),
                FixedUpdate.intern(),
                Update.intern(),
                PostUpdate.intern(),
            ] {
                app.configure_sets(schedule, DansModule(m).run_if(in_state(m)));
            }
            app.configure_sets(
                OnEnter(m),
                (Preparation::Avant, Preparation::Principale)
                    .chain()
                    .run_if(premiere_ouverture),
            )
            .add_systems(OnExit(m), endormir(m))
            .add_systems(
                OnEnter(m),
                (
                    reveiller(m).before(Preparation::Avant),
                    marquer_ouvert.after(Preparation::Principale),
                ),
            );
        }
    }
}

fn premiere_ouverture(ouverts: Res<Ouverts>, etat: Res<State<Module>>) -> bool {
    !ouverts.0.contains(etat.get())
}

fn marquer_ouvert(mut ouverts: ResMut<Ouverts>, etat: Res<State<Module>>) {
    ouverts.0.insert(*etat.get());
}

/// Rattache au module ouvert toute nouvelle entité racine visible ou caméra. Seul le module ouvert fait tourner ses
/// systèmes : ce qui apparaît pendant qu'il est ouvert est à lui.
fn etiqueter(
    mut commands: Commands,
    etat: Res<State<Module>>,
    nouvelles: Query<
        Entity,
        (
            Without<ChildOf>,
            Without<DuModule>,
            Without<Commun>,
            Or<(With<Visibility>, With<Camera>)>,
        ),
    >,
) {
    for e in &nouvelles {
        commands.entity(e).insert(DuModule(*etat.get()));
    }
}

/// Masque les entités du module quitté et éteint ses caméras, en notant leur état.
fn endormir(
    module: Module,
) -> impl FnMut(
    Commands,
    Query<(Entity, &DuModule, Option<&mut Visibility>, Option<&mut Camera>), Without<EnSommeil>>,
    Option<Res<GlobalAmbientLight>>,
    ResMut<Ambiances>,
) {
    move |mut commands, mut entites, ambiante, mut ambiances| {
        for (e, du, visibilite, camera) in &mut entites {
            if du.0 != module {
                continue;
            }
            let sommeil = EnSommeil {
                visibilite: visibilite.map(|mut v| std::mem::replace(&mut *v, Visibility::Hidden)),
                camera_active: camera.map(|mut c| std::mem::replace(&mut c.is_active, false)),
            };
            commands.entity(e).insert(sommeil);
        }
        if let Some(a) = ambiante {
            ambiances.0.insert(module, a.clone());
        }
    }
}

/// Rétablit les entités du module rouvert telles qu'elles étaient, et sa lumière ambiante.
fn reveiller(
    module: Module,
) -> impl FnMut(
    Commands,
    Query<(
        Entity,
        &DuModule,
        &EnSommeil,
        Option<&mut Visibility>,
        Option<&mut Camera>,
    )>,
    ResMut<Ambiances>,
) {
    move |mut commands, mut entites, mut ambiances| {
        for (e, du, sommeil, visibilite, camera) in &mut entites {
            if du.0 != module {
                continue;
            }
            if let (Some(mut v), Some(avant)) = (visibilite, sommeil.visibilite) {
                *v = avant;
            }
            if let (Some(mut c), Some(avant)) = (camera, sommeil.camera_active) {
                c.is_active = avant;
            }
            commands.entity(e).remove::<EnSommeil>();
        }
        if let Some(a) = ambiances.0.remove(&module) {
            commands.insert_resource(a);
        }
    }
}

/// Le moteur complet (fenêtre, egui, barre d'onglets). Les modules s'installent ensuite avec leurs `installer`.
pub struct MoteurPlugin {
    /// Onglet ouvert au lancement.
    pub module: Module,
}

impl Plugin for MoteurPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            EguiPlugin::default(),
            crate::polices::PolicesPlugin,
            crate::icone::IconePlugin,
            mcf_core::utilisation::TempsUtilisationPlugin(mcf_core::utilisation::Usage::Editeur),
            NoyauMoteurPlugin { module: self.module },
        ));
        // Dès la construction : l'onglet ouvert au lancement crée ses caméras avant `Startup` (`OnEnter` de l'état
        // initial), et egui leur donnerait un second contexte principal.
        app.world_mut()
            .resource_mut::<EguiGlobalSettings>()
            .auto_create_primary_context = false;
        for m in Module::TOUS {
            app.configure_sets(EguiPrimaryContextPass, DansModule(m).run_if(in_state(m)));
        }
        app.add_systems(Startup, preparer)
            .add_systems(Update, titre.run_if(state_changed::<Module>))
            .add_systems(
                EguiPrimaryContextPass,
                onglets.before(CARTE).before(SCENES).before(INTERFACES),
            );
    }
}

fn preparer(mut commands: Commands) {
    // Une seule caméra d'interface, au-dessus de celles des modules : leurs caméras gardent leur viewport sans
    // déplacer egui.
    commands.spawn((
        Name::new("caméra de l'interface du moteur"),
        Commun,
        PrimaryEguiContext,
        Camera2d,
        RenderLayers::none(),
        Camera {
            order: 10,
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            // Image propre à l'interface, effacée en transparent à chaque image (sans quoi d'anciens panneaux
            // restent incrustés sur les vues).
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
    ));
}

fn titre(etat: Res<State<Module>>, mut fenetre: Single<&mut Window, With<PrimaryWindow>>) {
    fenetre.title = format!("MCF Engine — {}", etat.get().nom());
}

/// Barre d'onglets, dessinée avant l'interface du module.
fn onglets(
    mut contexts: EguiContexts,
    etat: Res<State<Module>>,
    mut suivant: ResMut<NextState<Module>>,
    mut style_pose: Local<bool>,
    temps: Res<mcf_core::utilisation::TempsUtilisation>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    if !*style_pose {
        *style_pose = true;
        styler(ctx);
    }
    let mut racine = egui::Ui::new(
        ctx.clone(),
        "moteur".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::top("onglets_moteur")
        .frame(
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(16, 18, 22))
                .inner_margin(egui::Margin::symmetric(10, 5)),
        )
        .show(&mut racine, |ui| {
            ui.horizontal(|ui| {
                ui.strong("MCF Engine");
                ui.separator();
                for m in Module::TOUS {
                    let ouvert = *etat.get() == m;
                    if ui
                        .selectable_label(ouvert, m.nom())
                        .on_hover_text(m.description())
                        .clicked()
                        && !ouvert
                    {
                        suivant.set(m);
                    }
                }
                ui.separator();
                ui.menu_button("Temps d’utilisation", |ui| {
                    use mcf_core::utilisation::duree_lisible;
                    let totaux = temps.totaux();
                    ui.label(format!(
                        "Total d’utilisation : {}",
                        duree_lisible(totaux.editeur_secondes.saturating_add(totaux.jeu_secondes))
                    ));
                    ui.label(format!(
                        "Éditeur (cumul) : {}",
                        duree_lisible(totaux.editeur_secondes)
                    ));
                    ui.label(format!("Jeu (cumul) : {}", duree_lisible(totaux.jeu_secondes)));
                    ui.separator();
                    ui.label(format!(
                        "Cette session : {}",
                        duree_lisible(temps.session().as_secs())
                    ));
                    ui.small("Temps d’ouverture, arrière-plan compris. Aperçus inclus dans l’éditeur.");
                    if let Some(erreur) = temps.erreur() {
                        ui.colored_label(
                            egui::Color32::YELLOW,
                            format!("Sauvegarde indisponible : {erreur}"),
                        );
                    }
                });
            });
        });
    let reste = racine.available_rect_before_wrap();
    ctx.data_mut(|d| d.insert_temp(id_zone(), ZoneModule(reste)));
    Ok(())
}

/// Style commun à tous les modules.
fn styler(ctx: &egui::Context) {
    use egui::{FontFamily, FontId, TextStyle};
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(21.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(15.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(12.5, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(14.0, FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        let v = &mut s.visuals;
        let accent = egui::Color32::from_rgb(214, 132, 52);
        v.selection.bg_fill = accent;
        v.selection.stroke = egui::Stroke::new(1.0, egui::Color32::WHITE);
        v.hyperlink_color = accent;
        v.panel_fill = egui::Color32::from_rgb(24, 27, 33);
        v.window_fill = egui::Color32::from_rgb(30, 34, 41);
        v.widgets.inactive.weak_bg_fill = egui::Color32::from_rgb(44, 50, 60);
        v.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(64, 74, 90);
        v.widgets.active.weak_bg_fill = accent;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Preparations(Vec<Module>);

    #[derive(Resource, Default)]
    struct Passages(u32);

    fn app(module: Module) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, NoyauMoteurPlugin { module }))
            .init_resource::<Preparations>()
            .init_resource::<Passages>();
        for m in Module::TOUS {
            app.add_systems(
                OnEnter(m),
                (move |mut commands: Commands, mut p: ResMut<Preparations>| {
                    p.0.push(m);
                    commands.spawn((Name::new(m.nom()), Visibility::Visible));
                    commands.spawn(Camera::default());
                    commands.insert_resource(GlobalAmbientLight {
                        brightness: 100.0 * (m as u8 as f32 + 1.0),
                        ..default()
                    });
                })
                .in_set(Preparation::Principale),
            );
        }
        app.add_systems(
            Update,
            (|mut p: ResMut<Passages>| p.0 += 1).in_set(DansModule(Module::Scenes)),
        );
        app
    }

    fn aller(app: &mut App, m: Module) {
        app.world_mut().resource_mut::<NextState<Module>>().set(m);
        app.update();
    }

    fn entite(app: &mut App, m: Module) -> (Visibility, Option<&EnSommeil>, DuModule) {
        let w = app.world_mut();
        let mut q = w.query::<(&Name, &Visibility, Option<&EnSommeil>, &DuModule)>();
        let (_, v, s, d) = q
            .iter(w)
            .find(|(n, ..)| n.as_str() == m.nom())
            .expect("entité du module");
        (*v, s, *d)
    }

    #[test]
    fn un_module_n_est_prepare_qu_a_sa_premiere_ouverture() {
        let mut app = app(Module::Carte);
        app.update();
        assert_eq!(app.world().resource::<Preparations>().0, [Module::Carte]);
        aller(&mut app, Module::Scenes);
        aller(&mut app, Module::Carte);
        aller(&mut app, Module::Scenes);
        assert_eq!(
            app.world().resource::<Preparations>().0,
            [Module::Carte, Module::Scenes]
        );
    }

    #[test]
    fn quitter_un_onglet_masque_ses_entites_et_le_retour_les_retablit() {
        let mut app = app(Module::Carte);
        app.update();
        assert_eq!(entite(&mut app, Module::Carte).2, DuModule(Module::Carte));
        aller(&mut app, Module::Scenes);
        app.update();
        let (v, s, _) = entite(&mut app, Module::Carte);
        assert_eq!(v, Visibility::Hidden);
        assert!(s.is_some());
        assert_eq!(entite(&mut app, Module::Scenes).2, DuModule(Module::Scenes));
        assert_eq!(app.world().resource::<GlobalAmbientLight>().brightness, 200.0);
        let cameras_actives = |app: &mut App| {
            let w = app.world_mut();
            w.query::<&Camera>().iter(w).filter(|c| c.is_active).count()
        };
        assert_eq!(cameras_actives(&mut app), 1, "seule la caméra des scènes");

        aller(&mut app, Module::Carte);
        let (v, s, _) = entite(&mut app, Module::Carte);
        assert_eq!(v, Visibility::Visible);
        assert!(s.is_none());
        assert_eq!(entite(&mut app, Module::Scenes).0, Visibility::Hidden);
        assert_eq!(app.world().resource::<GlobalAmbientLight>().brightness, 100.0);
        assert_eq!(cameras_actives(&mut app), 1, "seule la caméra de la carte");
    }

    #[test]
    fn les_systemes_d_un_module_ne_tournent_que_dans_son_onglet() {
        let mut app = app(Module::Carte);
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Passages>().0, 0);
        aller(&mut app, Module::Scenes);
        app.update();
        assert_eq!(app.world().resource::<Passages>().0, 2);
        aller(&mut app, Module::Interfaces);
        app.update();
        assert_eq!(app.world().resource::<Passages>().0, 2);
    }

    #[test]
    fn les_entites_du_moteur_et_les_enfants_ne_sont_jamais_rattachees() {
        let mut app = app(Module::Carte);
        let commun = app.world_mut().spawn((Commun, Visibility::Visible)).id();
        app.update();
        let parent = app.world_mut().spawn(Visibility::Visible).id();
        let enfant = app.world_mut().spawn((Visibility::Visible, ChildOf(parent))).id();
        app.update();
        assert!(app.world().get::<DuModule>(commun).is_none());
        assert!(app.world().get::<DuModule>(enfant).is_none());
        assert_eq!(
            app.world().get::<DuModule>(parent).copied(),
            Some(DuModule(Module::Carte))
        );
    }
}

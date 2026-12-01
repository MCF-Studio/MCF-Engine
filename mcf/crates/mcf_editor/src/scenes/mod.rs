//! Gestionnaire de scènes (spec `docs/SPEC_GESTIONNAIRE_SCENES.md`) : `cargo editor -- --scenes [dossier projet]`.
//!
//! Projet par défaut : `mcf/jeu/`. Les scènes (`scenes/**/*.mcfscene.json`) sont lues, validées, instanciées et
//! écrites par `mcf_scene` (la même crate que le jeu) ; ce module n'ajoute que l'interface : liste des scènes,
//! hiérarchie, inspecteur, ajout d'entités et de modèles de la bibliothèque, annuler / refaire, aperçu.

mod document;
mod ui;
mod vue;

use std::path::{Path, PathBuf};

use bevy::{
    camera::{CameraOutputMode, visibility::RenderLayers},
    prelude::*,
    render::render_resource::BlendState,
};
use bevy_egui::{EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext};
use mcf_carte::bibliotheque::Bibliotheque;
use mcf_scene::Projet;
use mcf_scene::rendu::{CatalogueModeles, McfScenePlugin};

use crate::conception::bibliotheque as biblio;
use document::Document;

/// Caméra d'édition (libre).
#[derive(Component)]
pub struct CameraEditeur;

/// Zone de la fenêtre laissée à la vue 3D par les panneaux, et ce qu'egui capte.
#[derive(Resource, Default)]
pub struct ZoneVue {
    /// Rectangle libre (pixels logiques).
    pub rect: Rect,
    /// La souris est sur un panneau.
    pub souris_sur_ui: bool,
    /// Une saisie de texte a le clavier.
    pub clavier_ui: bool,
}

/// État complet de l'éditeur de scènes.
#[derive(Resource)]
pub struct Editeur {
    /// Projet et scène ouverts.
    pub doc: Document,
    /// Aperçu (Ctrl+P).
    pub apercu: vue::Apercu,
    /// État de l'interface (fenêtres, saisies).
    pub ui: ui::EtatUi,
    /// Bibliothèque d'assets (modèles posables).
    pub biblio: Option<Bibliotheque>,
}

/// Dossier projet du jeu par défaut : `mcf/jeu/`.
fn projet_par_defaut() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("jeu")
}

/// Lance l'éditeur de scènes sur un dossier projet (créé s'il n'existe pas et qu'il s'agit du projet par défaut).
pub fn lancer(dossier: Option<PathBuf>) -> AppExit {
    let dossier = dossier.unwrap_or_else(|| {
        let d = projet_par_defaut();
        let _ = std::fs::create_dir_all(&d);
        d
    });
    let projet = Projet::ouvrir(&dossier);
    let lu = biblio::charger(&biblio::racine_assets());
    let mut catalogue = CatalogueModeles::default();
    if let Some(b) = &lu.biblio {
        let racine = biblio::racine_assets().join(biblio::DOSSIER);
        for o in b
            .sections
            .iter()
            .flat_map(|s| &s.familles)
            .flat_map(|f| &f.objets)
        {
            // Seulement les modèles présents sur disque : les autres apparaissent « manquants » (cube magenta).
            if racine.join(&o.fichier).is_file() {
                catalogue
                    .chemins
                    .insert(o.id.clone(), format!("{}/{}", biblio::DOSSIER, o.fichier));
            }
        }
    }
    let mut doc = Document::nouveau(projet);
    if let Some(e) = &lu.erreur {
        doc.echec(format!("Bibliothèque d'assets indisponible : {e}"));
    }
    let titre = format!("MCF Editor — Scènes — {}", dossier.display());
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: titre,
                resolution: (1600, 900).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            EguiPlugin::default(),
            crate::polices::PolicesPlugin,
            crate::icone::IconePlugin,
            McfScenePlugin,
        ))
        .insert_resource(catalogue)
        .insert_resource(Editeur {
            doc,
            apercu: default(),
            ui: default(),
            biblio: lu.biblio,
        })
        .init_resource::<ZoneVue>()
        .add_systems(Startup, (preparer, vue::preparer_monde))
        .add_systems(
            Update,
            (
                raccourcis,
                vue::apercu,
                vue::synchroniser,
                vue::ajuster_viewport,
                vue::piloter_camera,
                vue::selectionner_au_clic,
                vue::dessiner,
            )
                .chain(),
        )
        .add_systems(EguiPrimaryContextPass, ui::interface)
        .run()
}

fn preparer(mut commands: Commands, mut egui: ResMut<EguiGlobalSettings>) {
    // Caméra dédiée à l'interface (comme la conception de carte) : la caméra 3D garde son viewport, et les caméras
    // des scènes (inactives) ne reçoivent jamais egui.
    egui.auto_create_primary_context = false;
    commands.spawn((
        PrimaryEguiContext,
        Camera2d,
        RenderLayers::none(),
        Camera {
            order: 10,
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
    ));
    commands.spawn((
        CameraEditeur,
        Camera3d::default(),
        Camera {
            clear_color: ClearColorConfig::Custom(Color::srgb(0.11, 0.12, 0.14)),
            ..default()
        },
        Transform::from_xyz(6.0, 5.0, 9.0).looking_at(Vec3::new(0.0, 0.5, 0.0), Vec3::Y),
    ));
    // Éclairage d'atelier (hors scène, jamais enregistré) : une scène sans lumière reste lisible.
    commands.insert_resource(GlobalAmbientLight {
        brightness: 400.0,
        ..default()
    });
    commands.spawn((
        Name::new("lumière d'atelier"),
        DirectionalLight {
            illuminance: 6_000.0,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Ctrl+S, Ctrl+Z, Ctrl+Y (ou Ctrl+Maj+Z), Ctrl+D, Suppr, Échap (désélection) — hors saisie de texte.
fn raccourcis(clavier: Res<ButtonInput<KeyCode>>, zone: Res<ZoneVue>, mut ed: ResMut<Editeur>) {
    if zone.clavier_ui || ed.apercu.actif {
        return;
    }
    let ctrl = clavier.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let maj = clavier.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let doc = &mut ed.doc;
    if ctrl && clavier.just_pressed(KeyCode::KeyS) {
        doc.enregistrer();
    } else if ctrl && (clavier.just_pressed(KeyCode::KeyY) || (maj && clavier.just_pressed(KeyCode::KeyZ))) {
        doc.refaire();
    } else if ctrl && clavier.just_pressed(KeyCode::KeyZ) {
        doc.annuler();
    } else if ctrl && clavier.just_pressed(KeyCode::KeyD) {
        doc.dupliquer_selection();
    } else if clavier.just_pressed(KeyCode::Delete) {
        doc.supprimer_selection();
    } else if clavier.just_pressed(KeyCode::Escape) {
        doc.selection = None;
    }
}

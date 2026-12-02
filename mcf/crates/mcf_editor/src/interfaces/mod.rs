//! Éditeur d'interfaces (spec `docs/SPEC_EDITEUR_INTERFACES.md`) : onglet « Interfaces » du moteur
//! (`cargo editor -- --interfaces [dossier projet]` l'ouvre au lancement).
//!
//! Projet par défaut : `mcf/jeu/`. Les interfaces (`interfaces/**/*.mcfui.json`) sont lues, validées, rendues et
//! écrites par `mcf_ui` (la même crate que le jeu) ; ce module n'ajoute que l'édition : canevas à la résolution de
//! référence, glisser / redimensionner à la souris avec magnétisme, hiérarchie, inspecteur, annuler / refaire,
//! copier / coller, aperçu interactif.

mod document;
mod ui;
mod vue;

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy_egui::EguiPrimaryContextPass;
use mcf_ui::Projet;
use mcf_ui::rendu::McfUiPlugin;

use document::Document;

/// Caméra de la fenêtre (fond, et cible de l'aperçu).
#[derive(Component)]
pub struct CameraFenetre;

/// Ce qu'egui capte (rempli pendant la passe egui, lu par les raccourcis).
#[derive(Resource, Default)]
pub struct Saisie {
    /// Une saisie de texte a le clavier.
    pub clavier_ui: bool,
    /// La souris est au-dessus du canevas.
    pub sur_canevas: bool,
}

/// État complet de l'éditeur d'interfaces.
#[derive(Resource)]
pub struct Editeur {
    /// Projet et interface ouverts.
    pub doc: Document,
    /// Aperçu (Ctrl+P).
    pub apercu: vue::Apercu,
    /// État de l'interface egui (canevas, fenêtres, saisies).
    pub ui: ui::EtatUi,
}

/// Dossier projet du jeu par défaut : `mcf/jeu/`.
fn projet_par_defaut() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("jeu")
}

/// Installe le module Interfaces (onglet « Interfaces » du moteur) sur un dossier projet (le projet par défaut est
/// créé s'il manque).
pub fn installer(app: &mut App, dossier: Option<PathBuf>) {
    let dossier = dossier.unwrap_or_else(|| {
        let d = projet_par_defaut();
        let _ = std::fs::create_dir_all(&d);
        d
    });
    let doc = Document::nouveau(Projet::ouvrir(&dossier));
    app.add_plugins(McfUiPlugin)
        .insert_resource(Editeur {
            doc,
            apercu: default(),
            ui: default(),
        })
        .init_resource::<Saisie>()
        .add_systems(
            OnEnter(crate::moteur::Module::Interfaces),
            (preparer, vue::preparer_canevas).in_set(crate::moteur::Preparation::Principale),
        )
        .add_systems(
            Update,
            (
                raccourcis,
                vue::apercu,
                vue::charger_images,
                vue::lire_rects,
                vue::synchroniser,
            )
                .chain()
                .in_set(crate::moteur::INTERFACES),
        )
        .add_systems(
            EguiPrimaryContextPass,
            ui::interface.in_set(crate::moteur::INTERFACES),
        );
}

fn preparer(mut commands: Commands) {
    // L'interface est dessinée par la caméra egui du moteur, jamais confondue avec celles des interfaces.
    // Fond de la fenêtre, et caméra de l'aperçu plein écran.
    commands.spawn((
        Name::new("caméra de la fenêtre"),
        CameraFenetre,
        Camera2d,
        Camera {
            order: 0,
            clear_color: ClearColorConfig::Custom(Color::srgb(0.07, 0.08, 0.10)),
            ..default()
        },
    ));
}

/// Ctrl+S, Ctrl+Z, Ctrl+Y (ou Ctrl+Maj+Z), Ctrl+C / Ctrl+V, Ctrl+D, Suppr, Échap, Ctrl+P, flèches (1 px, Maj :
/// 10 px) — hors saisie de texte.
fn raccourcis(clavier: Res<ButtonInput<KeyCode>>, saisie: Res<Saisie>, mut ed: ResMut<Editeur>) {
    if saisie.clavier_ui {
        return;
    }
    let ctrl = clavier.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let maj = clavier.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if ed.apercu.actif {
        if clavier.just_pressed(KeyCode::Escape) || (ctrl && clavier.just_pressed(KeyCode::KeyP)) {
            ed.apercu.basculer = true;
        }
        return;
    }
    if ctrl && clavier.just_pressed(KeyCode::KeyP) {
        ed.apercu.basculer = true;
        return;
    }
    let doc = &mut ed.doc;
    if ctrl && clavier.just_pressed(KeyCode::KeyS) {
        doc.enregistrer();
    } else if ctrl && (clavier.just_pressed(KeyCode::KeyY) || (maj && clavier.just_pressed(KeyCode::KeyZ))) {
        doc.refaire();
    } else if ctrl && clavier.just_pressed(KeyCode::KeyZ) {
        doc.annuler();
    } else if ctrl && clavier.just_pressed(KeyCode::KeyC) {
        doc.copier();
    } else if ctrl && clavier.just_pressed(KeyCode::KeyV) {
        doc.coller();
    } else if ctrl && clavier.just_pressed(KeyCode::KeyD) {
        doc.dupliquer_selection();
    } else if clavier.just_pressed(KeyCode::Delete) {
        doc.supprimer_selection();
    } else if clavier.just_pressed(KeyCode::Escape) {
        doc.selection = None;
    } else {
        let pas = if maj { 10.0 } else { 1.0 };
        let mut d = [0.0f32; 2];
        for (touche, dx, dy) in [
            (KeyCode::ArrowLeft, -pas, 0.0),
            (KeyCode::ArrowRight, pas, 0.0),
            (KeyCode::ArrowUp, 0.0, -pas),
            (KeyCode::ArrowDown, 0.0, pas),
        ] {
            if clavier.just_pressed(touche) {
                d[0] += dx;
                d[1] += dy;
            }
        }
        if d != [0.0, 0.0] {
            ui::decaler_selection(doc, d);
        }
    }
}

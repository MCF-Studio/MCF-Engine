//! Gestionnaire de scènes (spec `docs/SPEC_GESTIONNAIRE_SCENES.md`) : `cargo editor -- --scenes [dossier projet]`.
//!
//! Projet par défaut : `mcf/jeu/`. Les scènes (`scenes/**/*.mcfscene.json`) sont lues, validées, instanciées et
//! écrites par `mcf_scene` (la même crate que le jeu) ; ce module n'ajoute que l'interface : liste des scènes,
//! hiérarchie, inspecteur, ajout d'entités et de modèles de la bibliothèque, annuler / refaire, aperçu.
//!
//! **Bibliothèque du jeu** : si le dossier `assets` voisin du projet (`<projet>/../assets/`) contient un
//! `bibliotheque.json` (même format que celle du moteur, chemins relatifs à ce dossier `assets`), ses objets sont
//! ajoutés en tête de la bibliothèque du moteur et chargés par la source d'assets `jeu://` (lecture seule). Un
//! identifiant repris du moteur pour un autre modèle fait refuser la bibliothèque du jeu (message dans la barre).

mod document;
mod ui;
mod vue;

use std::path::{Path, PathBuf};

use bevy::{
    asset::io::{AssetSourceBuilder, file::FileAssetReader},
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
    let mut erreurs: Vec<String> = lu
        .erreur
        .map(|e| format!("Bibliothèque d'assets indisponible : {e}"))
        .into_iter()
        .collect();
    let mut bibliotheque = lu.biblio;
    if let Some(b) = &bibliotheque {
        let racine = biblio::racine_assets().join(biblio::DOSSIER);
        for o in objets(b) {
            // Seulement les modèles présents sur disque : les autres apparaissent « manquants » (cube magenta).
            if racine.join(&o.fichier).is_file() {
                catalogue
                    .chemins
                    .insert(o.id.clone(), format!("{}/{}", biblio::DOSSIER, o.fichier));
            }
        }
    }
    // Chemin absolu : la source `jeu://` résout les chemins relatifs depuis le dossier de l'exécutable.
    let assets_jeu = std::path::absolute(dossier.join("..").join("assets"))
        .unwrap_or_else(|_| dossier.join("..").join("assets"));
    let mut source_jeu = None;
    match bibliotheque_jeu(&assets_jeu) {
        Ok(None) => {}
        Err(e) => erreurs.push(format!("Bibliothèque du jeu refusée : {e}")),
        Ok(Some(jeu)) => match fusionner(bibliotheque.take(), jeu.clone()) {
            Ok(b) => {
                for o in objets(&jeu) {
                    if assets_jeu.join(&o.fichier).is_file() {
                        catalogue
                            .chemins
                            .insert(o.id.clone(), format!("{SOURCE_JEU}://{}", o.fichier));
                    }
                }
                info!(
                    "bibliothèque du jeu : {} objets ({})",
                    jeu.nombre(),
                    assets_jeu.display()
                );
                bibliotheque = Some(b);
                source_jeu = Some(assets_jeu);
            }
            Err((b, e)) => {
                bibliotheque = b;
                erreurs.push(format!("Bibliothèque du jeu refusée : {e}"));
            }
        },
    }
    let mut doc = Document::nouveau(projet);
    if !erreurs.is_empty() {
        doc.echec(erreurs.join(" · "));
    }
    let titre = format!("MCF Editor — Scènes — {}", dossier.display());
    let mut app = App::new();
    // Source `jeu://` : déclarée avant `AssetPlugin` ; lecture seule (ni écriture ni surveillance).
    if let Some(d) = source_jeu {
        app.register_asset_source(
            SOURCE_JEU,
            AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(d.clone()))),
        );
    }
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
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
        biblio: bibliotheque,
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

/// Source d'assets des modèles du jeu.
const SOURCE_JEU: &str = "jeu";
/// Catalogue de la bibliothèque du jeu, dans son dossier `assets`.
const FICHIER_JEU: &str = "bibliotheque.json";

fn objets(b: &Bibliotheque) -> impl Iterator<Item = &mcf_carte::bibliotheque::Objet> {
    b.sections
        .iter()
        .flat_map(|s| &s.familles)
        .flat_map(|f| &f.objets)
}

/// Lit `<assets>/bibliotheque.json` s'il existe (fichier ordinaire, borné, validé) ; `Ok(None)` s'il manque.
fn bibliotheque_jeu(assets: &Path) -> Result<Option<Bibliotheque>, String> {
    let chemin = assets.join(FICHIER_JEU);
    let meta = match std::fs::symlink_metadata(&chemin) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{} : {e}", chemin.display())),
    };
    if !meta.is_file() || meta.len() > mcf_carte::bibliotheque::MAX_OCTETS {
        return Err(format!(
            "{} : fichier ordinaire de 8 Mo au plus attendu",
            chemin.display()
        ));
    }
    let texte = std::fs::read_to_string(&chemin).map_err(|e| format!("{} : {e}", chemin.display()))?;
    Bibliotheque::depuis_json(&texte).map(Some)
}

/// Met les sections du jeu en tête de celles du moteur. Un identifiant présent des deux côtés est refusé (le jeu ne
/// remplace jamais un modèle du moteur en silence, et un même `fichier` n'a pas le même sens dans les deux) : la
/// bibliothèque du moteur est alors rendue telle quelle avec l'erreur.
fn fusionner(
    moteur: Option<Bibliotheque>,
    jeu: Bibliotheque,
) -> Result<Bibliotheque, (Option<Bibliotheque>, String)> {
    let Some(m) = moteur else {
        return Ok(jeu);
    };
    if let Some(o) = objets(&jeu).find(|o| m.chercher_id(&o.id).is_some()) {
        return Err((
            Some(m),
            format!("identifiant « {} » déjà pris par le moteur", o.id),
        ));
    }
    let mut b = jeu;
    b.sections.extend(m.sections.iter().cloned());
    match b.valider() {
        Ok(()) => Ok(b),
        Err(e) => Err((Some(m), e)),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn biblio(id: &str, fichier: &str) -> Bibliotheque {
        Bibliotheque::depuis_json(&format!(
            r#"{{"format":"mcfbibliotheque","version":1,"sections":[{{"id":"s_{id}","nom":"S","familles":[{{"id":"f","nom":"F","objets":[{{"id":"{id}","nom":"N","fichier":"{fichier}"}}]}}]}}]}}"#
        ))
        .expect("bibliothèque de test")
    }

    #[test]
    fn le_jeu_passe_en_tete_du_moteur() {
        let b = fusionner(
            Some(biblio("banc", "props/banc.glb")),
            biblio("pb_fort", "bibliotheque/pb/fort.glb"),
        )
        .expect("fusion");
        assert_eq!(b.sections[0].familles[0].objets[0].id, "pb_fort");
        assert!(b.chercher_id("banc").is_some());
    }

    #[test]
    fn un_identifiant_du_moteur_ne_peut_pas_etre_remplace() {
        let (rendue, e) = fusionner(
            Some(biblio("banc", "props/banc.glb")),
            biblio("banc", "autre/banc.glb"),
        )
        .expect_err("identifiant pris");
        assert!(e.contains("banc"));
        assert_eq!(
            rendue
                .expect("bibliothèque du moteur gardée")
                .chercher_id("banc")
                .expect("banc")
                .fichier,
            "props/banc.glb"
        );
    }

    #[test]
    fn bibliotheque_du_jeu_absente_ou_refusee() {
        let d = std::env::temp_dir().join(format!("mcf_biblio_jeu_{}", std::process::id()));
        std::fs::create_dir_all(&d).expect("dossier temporaire");
        assert_eq!(bibliotheque_jeu(&d), Ok(None));
        std::fs::write(
            d.join(FICHIER_JEU),
            r#"{"format":"mcfbibliotheque","version":1,"sections":[{"id":"s","nom":"S","familles":[{"id":"f","nom":"F","objets":[{"id":"x","nom":"X","fichier":"../hors.glb"}]}]}]}"#,
        )
        .expect("écriture");
        assert!(bibliotheque_jeu(&d).is_err());
        std::fs::remove_dir_all(&d).expect("nettoyage");
    }
}

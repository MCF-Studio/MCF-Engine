//! Côté Bevy de l'éditeur d'interfaces : l'interface est rendue par **le vrai `bevy_ui`** (crate `mcf_ui`, comme en
//! jeu) dans une texture à la résolution de référence, affichée dans le canevas egui. Les rectangles calculés par la
//! mise en page de Bevy servent à la sélection et aux poignées : ce qu'on manipule est ce que le jeu affiche.

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::ui::UiGlobalTransform;
use bevy_egui::{EguiTextureHandle, EguiUserTextures, egui};
use mcf_ui::IdEntite;
use mcf_ui::controles::{ValeurControle, ValeurUi};
use mcf_ui::rendu::{ActionUi, EchelleAuto, ElementUi, ImagesUi, InterfaceUi, instancier};

use super::Editeur;

/// Texture où l'interface est rendue, et ce qui en a été lu.
#[derive(Resource)]
pub struct Canevas {
    /// Image cible.
    pub image: Handle<Image>,
    /// Taille de l'image (résolution de référence affichée).
    pub taille: [u32; 2],
    /// Caméra qui rend l'interface dans l'image.
    pub camera: Entity,
    /// Texture egui de l'image.
    pub texture: egui::TextureId,
    /// Racine de l'interface instanciée.
    pub racine: Option<Entity>,
    /// Génération du document affichée.
    generation: u64,
    /// Génération des images affichée.
    generation_images: u64,
    /// Rectangles des éléments (px de la référence), lus après la mise en page.
    pub rects: HashMap<IdEntite, egui::Rect>,
    /// Éléments visibles (eux et leurs ancêtres).
    pub visibles: HashSet<IdEntite>,
}

/// Aperçu interactif plein écran (Ctrl+P).
#[derive(Default)]
pub struct Apercu {
    /// Aperçu affiché.
    pub actif: bool,
    /// Demande de bascule (appliquée par [`apercu`]).
    pub basculer: bool,
    /// Actions reçues pendant l'aperçu (les plus récentes à la fin).
    pub journal: Vec<String>,
    racine: Option<Entity>,
}

/// Couleur de fond du canevas (hors interface, jamais enregistrée).
pub const FOND_CANEVAS: Color = Color::srgb(0.20, 0.22, 0.26);

fn image_cible(taille: [u32; 2]) -> Image {
    Image::new_target_texture(taille[0], taille[1], TextureFormat::Bgra8UnormSrgb, None)
}

/// Crée l'image du canevas, sa caméra et la texture egui.
pub fn preparer_canevas(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut textures: ResMut<EguiUserTextures>,
    ed: Res<Editeur>,
) {
    let taille = ed.doc.interface.reference;
    let image = images.add(image_cible(taille));
    let camera = commands
        .spawn((
            Name::new("caméra du canevas d'interface"),
            Camera2d,
            Camera {
                order: -1,
                clear_color: ClearColorConfig::Custom(FOND_CANEVAS),
                ..default()
            },
            RenderTarget::Image(image.clone().into()),
        ))
        .id();
    let texture = textures.add_image(EguiTextureHandle::Strong(image.clone()));
    commands.insert_resource(Canevas {
        image,
        taille,
        camera,
        texture,
        racine: None,
        generation: 0,
        generation_images: 0,
        rects: HashMap::new(),
        visibles: HashSet::new(),
    });
}

/// Décode les PNG du projet (déjà contrôlés par `Projet::lire_image`) quand la liste change.
pub fn charger_images(
    mut ed: ResMut<Editeur>,
    mut ui_images: ResMut<ImagesUi>,
    mut images: ResMut<Assets<Image>>,
    mut vue: Local<u64>,
) {
    if *vue == ed.doc.generation_images {
        return;
    }
    *vue = ed.doc.generation_images;
    let Some(projet) = ed.doc.projet.clone() else {
        return;
    };
    ui_images.0.clear();
    let mut erreurs = Vec::new();
    for nom in ed.doc.images.clone() {
        let lu = projet.lire_image(&nom).and_then(|octets| {
            Image::from_buffer(
                &octets,
                ImageType::Extension("png"),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::Default,
                RenderAssetUsages::RENDER_WORLD,
            )
            .map_err(|e| format!("image « {nom} » : {e}"))
        });
        match lu {
            Ok(image) => {
                ui_images.0.insert(nom, images.add(image));
            }
            Err(e) => erreurs.push(e),
        }
    }
    if !erreurs.is_empty() {
        ed.doc.echec(format!("Images refusées : {}", erreurs.join(" ; ")));
    }
}

/// Lit les rectangles calculés par la mise en page (image précédente) de l'interface du canevas.
pub fn lire_rects(
    mut canevas: ResMut<Canevas>,
    racines: Query<&InterfaceUi>,
    noeuds: Query<(
        &ElementUi,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
    )>,
) {
    let Some(index) = canevas.racine.and_then(|r| racines.get(r).ok()).cloned() else {
        return;
    };
    let mut rects = HashMap::with_capacity(index.ids.len());
    let mut visibles = HashSet::new();
    for &entite in index.ids.values() {
        let Ok((e, calcul, transform, visible)) = noeuds.get(entite) else {
            continue;
        };
        let s = calcul.inverse_scale_factor();
        let taille = calcul.size() * s;
        let centre = transform.translation * s;
        let min = centre - taille / 2.0;
        rects.insert(
            e.id,
            egui::Rect::from_min_size(egui::pos2(min.x, min.y), egui::vec2(taille.x, taille.y)),
        );
        if visible.get() {
            visibles.insert(e.id);
        }
    }
    // Une interface vide de rectangle (mise en page pas encore passée) ne remplace pas la précédente.
    if !rects.is_empty() || index.ids.is_empty() {
        canevas.rects = rects;
        canevas.visibles = visibles;
    }
}

/// Reconstruit l'interface du canevas quand le document, les images ou la résolution changent.
pub fn synchroniser(
    mut commands: Commands,
    ed: Res<Editeur>,
    mut canevas: ResMut<Canevas>,
    ui_images: Res<ImagesUi>,
    mut images: ResMut<Assets<Image>>,
    mut textures: ResMut<EguiUserTextures>,
    mut cibles: Query<&mut RenderTarget>,
) {
    if ed.apercu.actif {
        return;
    }
    let reference = ed.doc.interface.reference;
    let mut reconstruire = canevas.generation != ed.doc.generation || ui_images.is_changed();
    if canevas.taille != reference {
        let ancienne = canevas.image.clone();
        let image = images.add(image_cible(reference));
        if let Ok(mut cible) = cibles.get_mut(canevas.camera) {
            *cible = RenderTarget::Image(image.clone().into());
        }
        textures.remove_image(&ancienne);
        images.remove(&ancienne);
        canevas.texture = textures.add_image(EguiTextureHandle::Strong(image.clone()));
        canevas.image = image;
        canevas.taille = reference;
        reconstruire = true;
    }
    if !reconstruire && canevas.generation_images == ed.doc.generation_images {
        return;
    }
    if let Some(r) = canevas.racine.take() {
        commands.entity(r).despawn();
    }
    let camera = canevas.camera;
    canevas.racine = Some(instancier(
        &mut commands,
        &ed.doc.interface,
        &ui_images,
        Some(camera),
    ));
    canevas.generation = ed.doc.generation;
    canevas.generation_images = ed.doc.generation_images;
}

/// Entre dans l'aperçu plein écran (interface interactive, à l'échelle de la fenêtre) ou en sort.
pub fn apercu(
    mut commands: Commands,
    mut ed: ResMut<Editeur>,
    ui_images: Res<ImagesUi>,
    fond: Query<Entity, With<super::CameraFenetre>>,
    mut ui_scale: ResMut<UiScale>,
    mut actions: MessageReader<ActionUi>,
    mut valeurs: MessageReader<ValeurUi>,
) {
    let ed = &mut *ed;
    if ed.apercu.actif {
        for a in actions.read() {
            let nom = ed
                .doc
                .interface
                .element(a.element)
                .map_or_else(|| "?".to_string(), |e| e.nom.clone());
            ed.apercu.journal.push(format!("« {nom} » : action {}", a.action));
        }
        for v in valeurs.read() {
            let nom = ed
                .doc
                .interface
                .element(v.element)
                .map_or_else(|| "?".to_string(), |e| e.nom.clone());
            let valeur = match &v.valeur {
                ValeurControle::Booleen(b) => {
                    if *b {
                        "oui".to_string()
                    } else {
                        "non".to_string()
                    }
                }
                ValeurControle::Nombre(n) => format!("{n}"),
                ValeurControle::Choix { indice, texte } => format!("{indice} « {texte} »"),
                ValeurControle::Texte(t) => format!("« {t} »"),
            };
            // Le glisser d'un curseur envoie une valeur par image : on ne garde que la dernière ligne.
            let ligne = format!("« {nom} » : action {} = {valeur}", v.action);
            let prefixe = format!("« {nom} » : action {} = ", v.action);
            ed.apercu.journal.pop_if(|l| l.starts_with(&prefixe));
            ed.apercu.journal.push(ligne);
        }
        while ed.apercu.journal.len() > 8 {
            ed.apercu.journal.remove(0);
        }
    } else {
        actions.clear();
        valeurs.clear();
    }
    if !std::mem::take(&mut ed.apercu.basculer) {
        return;
    }
    if ed.apercu.actif {
        if let Some(r) = ed.apercu.racine.take() {
            commands.entity(r).despawn();
        }
        commands.remove_resource::<EchelleAuto>();
        ui_scale.0 = 1.0;
        ed.apercu.actif = false;
        // Le canevas a pu être mis à l'échelle pendant l'aperçu : on le reconstruit.
        ed.doc.toucher();
        ed.doc.info("Retour à l'édition.");
    } else {
        if ed.doc.ouverte.is_none() {
            ed.doc.echec("Aucune interface ouverte.");
            return;
        }
        let Ok(camera) = fond.single() else { return };
        ed.apercu.racine = Some(instancier(
            &mut commands,
            &ed.doc.interface,
            &ui_images,
            Some(camera),
        ));
        commands.insert_resource(EchelleAuto {
            hauteur_reference: ed.doc.interface.reference[1] as f32,
        });
        ed.apercu.journal.clear();
        ed.apercu.actif = true;
        ed.doc
            .info("Aperçu : survolez et cliquez les boutons ; Échap pour revenir.");
    }
}

//! Interface egui de l'éditeur de scènes : barre du haut, liste des scènes, hiérarchie (glisser pour reparenter),
//! inspecteur, fenêtres de choix (modèle de la bibliothèque, prefab), confirmations.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use mcf_carte::bibliotheque::Bibliotheque;
use mcf_scene::format::{
    ANGLE_SPOT, DIMENSION, FOV, MAX_LUMENS, MAX_LUX, MAX_NOM, MAX_PARAMETRES, PORTEE, id_scene_sur, ident_sur,
};
use mcf_scene::{
    Apparition, CameraScene, Collision, Comportement, Entite, Forme, GenreCollision, GenreLumiere, IdEntite,
    Lumiere, Valeur,
};

use super::document::Document;
use super::vue::libelle_lumiere;
use super::{CameraEditeur, Editeur, ZoneVue};
use crate::{icones, theme};

/// Pour quoi la fenêtre de choix de modèle est ouverte.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CibleModele {
    /// Nouvelle entité.
    Ajouter,
    /// Modèle de l'entité sélectionnée.
    Remplacer,
}

/// Confirmation en attente.
#[derive(Clone, PartialEq, Eq)]
enum Confirmation {
    /// Ouvrir une autre scène alors que la courante est modifiée.
    Ouvrir(String),
    /// Mettre la scène ouverte à la corbeille.
    Supprimer,
}

/// Type d'un nouveau paramètre de comportement.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum TypeValeur {
    #[default]
    Nombre,
    Booleen,
    Texte,
    Vecteur,
}

/// État de l'interface.
#[derive(Default)]
pub struct EtatUi {
    nouvel_id: String,
    autre_id: String,
    confirmation: Option<Confirmation>,
    choix_modele: Option<CibleModele>,
    choix_instance: bool,
    recherche: String,
    filtre_scenes: String,
    section: usize,
    famille: usize,
    replies: HashSet<IdEntite>,
    nouveau_param: HashMap<usize, (String, TypeValeur)>,
}

/// Actions décidées pendant le dessin de la hiérarchie, appliquées ensuite.
enum Action {
    Selectionner(IdEntite),
    Reparenter(IdEntite, Option<IdEntite>),
    Deplacer(IdEntite, i32),
    Supprimer(IdEntite),
    Dupliquer(IdEntite),
    Replier(IdEntite),
    OuvrirSource(String),
}

/// Garde les caractères admis dans un identifiant (`a-z 0-9 _ -`, plus `/` pour une scène), en minuscules.
fn filtrer_ident(s: &mut String, avec_barre: bool) {
    let propre: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c == ' ' { '_' } else { c })
        .filter(|c| {
            c.is_ascii_lowercase()
                || c.is_ascii_digit()
                || *c == '_'
                || *c == '-'
                || (avec_barre && *c == '/')
        })
        .take(64)
        .collect();
    if *s != propre {
        *s = propre;
    }
}

/// Point d'insertion d'une nouvelle entité : sol visé par la caméra (à moins de 40 m), sinon 5 m devant.
fn point_vise(cam: Option<&Transform>) -> [f32; 3] {
    let Some(t) = cam else { return [0.0; 3] };
    let avant = *t.forward();
    if avant.y < -0.05 {
        let d = -t.translation.y / avant.y;
        if (0.0..40.0).contains(&d) {
            let p = t.translation + avant * d;
            return [(p.x * 10.0).round() / 10.0, 0.0, (p.z * 10.0).round() / 10.0];
        }
    }
    let p = t.translation + avant * 5.0;
    [p.x, p.y.max(0.0), p.z]
}

pub fn interface(
    mut contexts: EguiContexts,
    mut ed: ResMut<Editeur>,
    mut zone: ResMut<ZoneVue>,
    camera: Query<&Transform, With<CameraEditeur>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let ed = &mut *ed;
    let mut racine = egui::Ui::new(
        ctx.clone(),
        "racine".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(crate::moteur::zone(ctx)),
    );
    let cam = camera.single().ok();

    if ed.apercu.actif {
        egui::Panel::top("apercu")
            .frame(theme::cadre_barre_outils())
            .exact_size(theme::HAUTEUR_BARRE_OUTILS)
            .show_separator_line(false)
            .show(&mut racine, |ui| {
                theme::rangee_barre(ui, theme::HAUTEUR_BARRE_OUTILS, |ui| {
                    ui.label(
                        egui::RichText::new(format!("{}  Aperçu", icones::LECTURE))
                            .font(theme::police_titre(13.5))
                            .color(theme::couleur::ACCENT),
                    );
                    theme::separateur_vertical(ui);
                    ui.label(egui::RichText::new(&ed.doc.message).color(theme::couleur::TEXTE_DOUX));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::bouton_outil(ui, icones::FERMER, "Revenir à l'édition", false)
                            .on_hover_text("Échap")
                            .clicked()
                        {
                            ed.apercu.basculer = true;
                        }
                    });
                });
            });
    } else {
        barre_haut(&mut racine, ed, cam);
        theme::barre_etat(&mut racine, &ed.doc.message, ed.doc.erreur);
        egui::Panel::left("scenes")
            .frame(theme::cadre_panneau())
            .resizable(true)
            .default_size(290.0)
            .size_range(220.0..=480.0)
            .show(&mut racine, |ui| {
                liste_scenes(ui, ed);
                ui.separator();
                hierarchie(ui, ed);
            });
        egui::Panel::right("inspecteur")
            .frame(theme::cadre_panneau())
            .resizable(true)
            .default_size(320.0)
            .size_range(260.0..=520.0)
            .show(&mut racine, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| inspecteur(ui, ed));
            });
        fenetre_modele(ctx, ed, cam);
        fenetre_instance(ctx, ed, cam);
        fenetre_confirmation(ctx, ed);
    }

    let reste = racine.available_rect_before_wrap();
    zone.rect = Rect::new(reste.min.x, reste.min.y, reste.max.x, reste.max.y);
    zone.souris_sur_ui = ctx.is_pointer_over_egui() || ctx.egui_wants_pointer_input();
    zone.clavier_ui = ctx.egui_wants_keyboard_input();
    // Fin de geste : souris relâchée et aucune saisie en cours → un instantané pour annuler.
    if !ctx.input(|i| i.pointer.any_down()) && !zone.clavier_ui {
        ed.doc.valider_geste();
    }
    Ok(())
}

fn barre_haut(racine: &mut egui::Ui, ed: &mut Editeur, cam: Option<&Transform>) {
    egui::Panel::top("haut")
        .frame(theme::cadre_barre_outils())
        .exact_size(theme::HAUTEUR_BARRE_OUTILS)
        .show_separator_line(false)
        .show(racine, |ui| {
            theme::rangee_barre(ui, theme::HAUTEUR_BARRE_OUTILS, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                match &ed.doc.ouverte {
                    Some(id) => {
                        theme::nom_document(ui, id, ed.doc.modifie);
                    }
                    None => {
                        ui.label(
                            egui::RichText::new("Aucune scène ouverte").color(theme::couleur::TEXTE_FAIBLE),
                        );
                    }
                }
                ui.add_space(theme::espace::XS);
                let ouverte = ed.doc.ouverte.is_some();
                if ui
                    .add_enabled_ui(ed.doc.peut_annuler(), |ui| theme::bouton_outil(ui, icones::ANNULER, "", false))
                    .inner
                    .on_hover_text("Annuler (Ctrl+Z)")
                    .clicked()
                {
                    ed.doc.annuler();
                }
                if ui
                    .add_enabled_ui(ed.doc.peut_refaire(), |ui| theme::bouton_outil(ui, icones::REFAIRE, "", false))
                    .inner
                    .on_hover_text("Refaire (Ctrl+Y)")
                    .clicked()
                {
                    ed.doc.refaire();
                }
                if ui
                    .add_enabled_ui(ouverte, |ui| theme::bouton_outil(ui, icones::ENREGISTRER, "", false))
                    .inner
                    .on_hover_text("Enregistrer (Ctrl+S)")
                    .clicked()
                {
                    ed.doc.enregistrer();
                }
                theme::separateur_vertical(ui);
                ui.add_enabled_ui(ouverte, |ui| {
                    let rep = theme::bouton_outil(ui, icones::AJOUTER, "Ajouter", false)
                        .on_hover_text("Ajouter une entité, un modèle de la bibliothèque, une scène (prefab)");
                    egui::Popup::menu(&rep).show(|ui| menu_ajouter(ui, ed, cam));
                });
                if theme::bouton_outil(ui, icones::LECTURE, "Aperçu", false)
                    .on_hover_text(
                        "Ctrl+P : voir la scène depuis sa caméra principale ou son point d'apparition, puis revenir \
                         exactement à l'édition (rien n'est simulé pour l'instant).",
                    )
                    .clicked()
                {
                    ed.apercu.basculer = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::bulle_aide(
                        ui,
                        "Clic droit + ZQSD : caméra\nF : cadrer la sélection\nSuppr : supprimer\nCtrl+D : dupliquer\n\
                         Ctrl+C / Ctrl+V : copier / coller",
                    );
                });
            });
        });
}

/// Ce que le menu « Ajouter » peut créer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ajout {
    Vide,
    Modele,
    Instance,
    Lumiere(GenreLumiere),
    Camera,
    Apparition,
    Zone,
    Collision,
}

/// Menu « Ajouter » : tuiles rangées par genre.
fn menu_ajouter(ui: &mut egui::Ui, ed: &mut Editeur, cam: Option<&Transform>) {
    ui.set_width(300.0);
    let groupes: [(&str, &[(Ajout, &str, &str, &str)]); 3] = [
        (
            "Objets",
            &[
                (
                    Ajout::Vide,
                    icones::COMPOSANT,
                    "Entité vide",
                    "Entité sans composant (sert de groupe)",
                ),
                (
                    Ajout::Modele,
                    icones::OBJET,
                    "Modèle",
                    "Un modèle de la bibliothèque",
                ),
                (
                    Ajout::Instance,
                    icones::PAQUET,
                    "Prefab",
                    "Une autre scène du projet, en instance",
                ),
            ],
        ),
        (
            "Lumières et caméra",
            &[
                (
                    Ajout::Lumiere(GenreLumiere::Point),
                    icones::LUMIERE,
                    "Ponctuelle",
                    "Lumière ponctuelle",
                ),
                (
                    Ajout::Lumiere(GenreLumiere::Spot),
                    icones::CIBLE,
                    "Spot",
                    "Spot orienté vers le bas",
                ),
                (
                    Ajout::Lumiere(GenreLumiere::Soleil),
                    icones::SOLEIL,
                    "Soleil",
                    "Lumière directionnelle",
                ),
                (
                    Ajout::Camera,
                    icones::CAMERA,
                    "Caméra",
                    "Caméra principale de la scène",
                ),
            ],
        ),
        (
            "Jeu",
            &[
                (
                    Ajout::Apparition,
                    icones::APPARITION,
                    "Apparition",
                    "Point d'apparition d'un joueur",
                ),
                (
                    Ajout::Zone,
                    icones::ZONE,
                    "Zone",
                    "Zone de déclenchement (boîte de 2 m)",
                ),
                (
                    Ajout::Collision,
                    icones::COLLISION,
                    "Collision",
                    "Obstacle en boîte de 1 m",
                ),
            ],
        ),
    ];
    let mut clic = None;
    for (titre, elements) in groupes {
        theme::titre_section(ui, titre, None);
        if let Some(a) = theme::tuiles(ui, elements, |_| false, 84.0) {
            clic = Some(a);
        }
    }
    let Some(clic) = clic else { return };
    let position = point_vise(cam);
    let nouvelle = |nom: &str| {
        let mut e = Entite::nouvelle(nom);
        e.position = position;
        e
    };
    let ajout = match clic {
        Ajout::Vide => Some(nouvelle("Entité")),
        Ajout::Modele => {
            ed.ui.choix_modele = Some(CibleModele::Ajouter);
            None
        }
        Ajout::Instance => {
            ed.ui.choix_instance = true;
            None
        }
        Ajout::Lumiere(genre) => {
            let mut e = nouvelle(match genre {
                GenreLumiere::Point => "Lumière ponctuelle",
                g => libelle_lumiere(g),
            });
            e.position[1] += if genre == GenreLumiere::Soleil { 10.0 } else { 2.5 };
            if genre != GenreLumiere::Point {
                // Vers le bas, en biais.
                e.rotation = Quat::from_euler(EulerRot::YXZ, 0.6, -1.0, 0.0).to_array();
            }
            e.lumiere = Some(Lumiere::defaut(genre));
            Some(e)
        }
        Ajout::Camera => {
            let mut e = nouvelle("Caméra");
            e.position[1] += 1.7;
            e.camera = Some(CameraScene {
                principale: true,
                ..default()
            });
            Some(e)
        }
        Ajout::Apparition => {
            let mut e = nouvelle("Apparition");
            e.apparition = Some(Apparition::default());
            Some(e)
        }
        Ajout::Zone => {
            let mut e = nouvelle("Zone");
            e.position[1] += 1.0;
            e.collision = Some(Collision {
                forme: Forme::Boite { taille: [2.0; 3] },
                genre: GenreCollision::Declencheur,
            });
            Some(e)
        }
        Ajout::Collision => {
            let mut e = nouvelle("Collision");
            e.position[1] += 0.5;
            e.collision = Some(Collision {
                forme: Forme::Boite { taille: [1.0; 3] },
                genre: GenreCollision::Statique,
            });
            Some(e)
        }
    };
    if let Some(e) = ajout {
        ed.doc.ajouter(e);
    }
    ui.close();
}

// ---------------------------------------------------------------------------------------------------------------
// Liste des scènes
// ---------------------------------------------------------------------------------------------------------------

fn liste_scenes(ui: &mut egui::Ui, ed: &mut Editeur) {
    theme::titre_panneau(ui, "Scènes du projet", |_| {});
    let Some(projet) = &ed.doc.projet else {
        theme::message(ui, theme::Sens::Erreur, "Aucun projet ouvert.");
        return;
    };
    theme::astuce(ui, projet.racine().display().to_string());
    if ed.doc.liste.len() > 6 {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(icones::CHERCHER).color(theme::couleur::TEXTE_FAIBLE));
            ui.add(
                egui::TextEdit::singleline(&mut ed.ui.filtre_scenes)
                    .hint_text("Chercher une scène")
                    .desired_width(f32::INFINITY),
            );
        });
    }
    let filtre = ed.ui.filtre_scenes.trim().to_lowercase();
    let mut a_ouvrir = None;
    egui::ScrollArea::vertical()
        .id_salt("liste_scenes")
        .max_height(220.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if ed.doc.liste.is_empty() {
                theme::astuce(ui, "Aucune scène : créez-en une ci-dessous.");
            }
            for id in ed
                .doc
                .liste
                .iter()
                .filter(|id| filtre.is_empty() || id.contains(&filtre))
            {
                let actif = ed.doc.ouverte.as_deref() == Some(id.as_str());
                let texte = egui::RichText::new(format!("{}  {id}", icones::SCENE)).color(if actif {
                    theme::couleur::ACCENT_CLAIR
                } else {
                    theme::couleur::TEXTE_DOUX
                });
                let r = ui.add(
                    egui::Button::selectable(actif, (texte, egui::Atom::grow()))
                        .min_size(egui::vec2(ui.available_width(), 24.0))
                        .wrap_mode(egui::TextWrapMode::Truncate),
                );
                if r.clicked() && !actif {
                    a_ouvrir = Some(id.clone());
                }
            }
        });
    if let Some(id) = a_ouvrir {
        if ed.doc.modifie {
            ed.ui.confirmation = Some(Confirmation::Ouvrir(id));
        } else {
            ed.doc.ouvrir(&id);
        }
    }
    ui.add_space(theme::espace::XS);
    ui.horizontal(|ui| {
        filtrer_ident(&mut ed.ui.nouvel_id, true);
        let ok = id_scene_sur(&ed.ui.nouvel_id);
        let creer = ui.add_enabled_ui(ok, |ui| theme::bouton_outil(ui, icones::AJOUTER, "Créer", false));
        ui.add(
            egui::TextEdit::singleline(&mut ed.ui.nouvel_id)
                .hint_text("dossier/nom_de_scene")
                .desired_width(f32::INFINITY),
        );
        if creer
            .inner
            .on_hover_text("Nouvelle scène vide (a-z, 0-9, _ et -, / pour un sous-dossier)")
            .clicked()
        {
            let id = std::mem::take(&mut ed.ui.nouvel_id);
            if ed.doc.modifie {
                ed.doc
                    .echec("Enregistrez ou annulez d'abord les modifications de la scène ouverte.");
                ed.ui.nouvel_id = id;
            } else {
                ed.doc.creer(&id);
            }
        }
    });
    if ed.doc.ouverte.is_some() {
        egui::CollapsingHeader::new("Renommer, dupliquer, supprimer")
            .default_open(false)
            .show(ui, |ui| {
                filtrer_ident(&mut ed.ui.autre_id, true);
                ui.add(
                    egui::TextEdit::singleline(&mut ed.ui.autre_id)
                        .hint_text("nouvel identifiant")
                        .desired_width(f32::INFINITY),
                );
                let ok = id_scene_sur(&ed.ui.autre_id);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled_ui(ok, |ui| theme::bouton_outil(ui, icones::TRACE, "Renommer", false))
                        .inner
                        .on_hover_text("Les instances de cette scène dans le projet sont mises à jour.")
                        .clicked()
                    {
                        let id = std::mem::take(&mut ed.ui.autre_id);
                        ed.doc.renommer(&id);
                    }
                    if ui
                        .add_enabled_ui(ok, |ui| {
                            theme::bouton_outil(ui, icones::COPIER, "Dupliquer", false)
                        })
                        .inner
                        .on_hover_text("Copie la scène ouverte sous le nouvel identifiant.")
                        .clicked()
                    {
                        let id = std::mem::take(&mut ed.ui.autre_id);
                        ed.doc.dupliquer(&id);
                    }
                    if theme::bouton_outil(ui, icones::SUPPRIMER, "Supprimer", false)
                        .on_hover_text(
                            "Déplacée dans .corbeille/ du projet ; refusé si la scène sert de prefab.",
                        )
                        .clicked()
                    {
                        ed.ui.confirmation = Some(Confirmation::Supprimer);
                    }
                });
                if !ed.doc.scene.nom.is_empty() {
                    let r = theme::reglage(ui, "Nom affiché", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut ed.doc.scene.nom)
                                .char_limit(MAX_NOM)
                                .desired_width(f32::INFINITY),
                        )
                    });
                    if r.changed() {
                        ed.doc.toucher();
                    }
                }
            });
    }
}

fn fenetre_confirmation(ctx: &egui::Context, ed: &mut Editeur) {
    let Some(c) = ed.ui.confirmation.clone() else {
        return;
    };
    let mut fermer = false;
    egui::Window::new("Confirmer")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| match &c {
            Confirmation::Ouvrir(id) => {
                ui.label("La scène ouverte a des modifications non enregistrées.");
                ui.horizontal(|ui| {
                    if ui.button("Enregistrer puis ouvrir").clicked() {
                        if ed.doc.enregistrer() {
                            ed.doc.ouvrir(id);
                        }
                        fermer = true;
                    }
                    if ui.button("Abandonner les modifications").clicked() {
                        ed.doc.ouvrir(id);
                        fermer = true;
                    }
                    if ui.button("Rester").clicked() {
                        fermer = true;
                    }
                });
            }
            Confirmation::Supprimer => {
                let id = ed.doc.ouverte.clone().unwrap_or_default();
                ui.label(format!("Mettre « {id} » à la corbeille du projet ?"));
                ui.horizontal(|ui| {
                    if ui.button("Supprimer").clicked() {
                        ed.doc.supprimer();
                        fermer = true;
                    }
                    if ui.button("Annuler").clicked() {
                        fermer = true;
                    }
                });
            }
        });
    if fermer {
        ed.ui.confirmation = None;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Hiérarchie
// ---------------------------------------------------------------------------------------------------------------

/// Icône d'une entité selon son composant principal.
fn icone(e: &Entite) -> &'static str {
    if e.instance.is_some() {
        icones::PAQUET
    } else if e.modele.is_some() {
        icones::OBJET
    } else if let Some(l) = &e.lumiere {
        match l.genre {
            GenreLumiere::Soleil => icones::SOLEIL,
            GenreLumiere::Spot => icones::CIBLE,
            GenreLumiere::Point => icones::LUMIERE,
        }
    } else if e.camera.is_some() {
        icones::CAMERA
    } else if e.apparition.is_some() {
        icones::APPARITION
    } else if let Some(c) = &e.collision {
        if c.genre == GenreCollision::Declencheur {
            icones::ZONE
        } else {
            icones::COLLISION
        }
    } else {
        icones::COMPOSANT
    }
}

/// Retrait d'un niveau de la hiérarchie (px).
const RETRAIT: f32 = 14.0;

fn hierarchie(ui: &mut egui::Ui, ed: &mut Editeur) {
    theme::titre_section(
        ui,
        "Hiérarchie",
        Some(
            "Glisser une ligne sur une autre : reparenter.\nGlisser dans le vide : remettre à la racine.\nClic droit : monter, descendre, dupliquer, supprimer.",
        ),
    );
    if let Some(e) = &ed.doc.erreur_dependances {
        theme::message(ui, theme::Sens::Erreur, format!("Prefabs : {e}"));
    }
    let doc = &ed.doc;
    let mut enfants: HashMap<Option<IdEntite>, Vec<usize>> = HashMap::new();
    for (i, e) in doc.scene.entites.iter().enumerate() {
        enfants.entry(e.parent).or_default().push(i);
    }
    let mut actions = Vec::new();
    egui::ScrollArea::vertical()
        .id_salt("hierarchie")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            if doc.ouverte.is_none() {
                theme::etat_vide(
                    ui,
                    icones::SCENE,
                    "Aucune scène ouverte",
                    "Choisissez ou créez une scène au-dessus.",
                );
            } else if doc.scene.entites.is_empty() {
                theme::etat_vide(
                    ui,
                    icones::AJOUTER,
                    "Scène vide",
                    "« Ajouter » dans la barre du haut.",
                );
            }
            for &i in enfants.get(&None).map(Vec::as_slice).unwrap_or(&[]) {
                ligne(ui, doc, &enfants, i, 0, &ed.ui.replies, &mut actions);
            }
            // Dépôt hors de toute ligne : retour à la racine.
            let reste = ui.allocate_response(
                egui::vec2(ui.available_width(), ui.available_height().max(40.0)),
                egui::Sense::hover(),
            );
            if reste.dnd_hover_payload::<IdEntite>().is_some() {
                ui.painter().rect_stroke(
                    reste.rect,
                    4.0,
                    egui::Stroke::new(1.0, theme::couleur::BORD_FORT),
                    egui::StrokeKind::Inside,
                );
            }
            if let Some(id) = reste.dnd_release_payload::<IdEntite>() {
                actions.push(Action::Reparenter(*id, None));
            }
        });
    for a in actions {
        match a {
            Action::Selectionner(id) => ed.doc.selection = Some(id),
            Action::Reparenter(id, parent) => {
                ed.doc.reparenter(id, parent);
            }
            Action::Deplacer(id, sens) => ed.doc.deplacer_parmi_freres(id, sens),
            Action::Supprimer(id) => {
                ed.doc.selection = Some(id);
                ed.doc.supprimer_selection();
            }
            Action::Dupliquer(id) => {
                ed.doc.selection = Some(id);
                ed.doc.dupliquer_selection();
            }
            Action::Replier(id) => {
                if !ed.ui.replies.remove(&id) {
                    ed.ui.replies.insert(id);
                }
            }
            Action::OuvrirSource(id) => {
                if ed.doc.modifie {
                    ed.ui.confirmation = Some(Confirmation::Ouvrir(id));
                } else {
                    ed.doc.ouvrir(&id);
                }
            }
        }
    }
}

fn ligne(
    ui: &mut egui::Ui,
    doc: &Document,
    enfants: &HashMap<Option<IdEntite>, Vec<usize>>,
    i: usize,
    profondeur: usize,
    replies: &HashSet<IdEntite>,
    actions: &mut Vec<Action>,
) {
    let e = &doc.scene.entites[i];
    let sous = enfants.get(&Some(e.id)).map(Vec::as_slice).unwrap_or(&[]);
    let replie = replies.contains(&e.id);
    let choisie = doc.selection == Some(e.id);
    let rangee = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(profondeur as f32 * RETRAIT);
        if sous.is_empty() {
            ui.add_space(18.0);
        } else {
            let chevron = if replie {
                icones::CHEVRON_DROITE
            } else {
                icones::CHEVRON_BAS
            };
            if ui
                .add_sized(
                    [18.0, 22.0],
                    egui::Button::new(egui::RichText::new(chevron).color(theme::couleur::TEXTE_FAIBLE))
                        .frame(false),
                )
                .on_hover_text(if replie { "Déplier" } else { "Replier" })
                .clicked()
            {
                actions.push(Action::Replier(e.id));
            }
        }
        let couleur_icone = if choisie {
            theme::couleur::ACCENT_CLAIR
        } else if e.visible {
            theme::couleur::ACCENT
        } else {
            theme::couleur::TEXTE_FAIBLE
        };
        let couleur_nom = if e.visible {
            theme::couleur::TEXTE
        } else {
            theme::couleur::TEXTE_FAIBLE
        };
        let mut texte = egui::text::LayoutJob::default();
        let police = egui::FontId::proportional(13.5);
        texte.append(
            icone(e),
            0.0,
            egui::TextFormat::simple(police.clone(), couleur_icone),
        );
        texte.append(&e.nom, 8.0, egui::TextFormat::simple(police.clone(), couleur_nom));
        if !e.visible {
            texte.append(
                icones::OEIL_BARRE,
                8.0,
                egui::TextFormat::simple(police, theme::couleur::TEXTE_FAIBLE),
            );
        }
        // L'atome extensible à droite garde le texte à gauche sur toute la largeur.
        let r = ui.add(
            egui::Button::selectable(choisie, (texte, egui::Atom::grow()))
                .min_size(egui::vec2(ui.available_width(), 22.0))
                .wrap_mode(egui::TextWrapMode::Truncate)
                .sense(egui::Sense::click_and_drag()),
        );
        let r = if e.visible { r } else { r.on_hover_text("Masquée") };
        r.dnd_set_drag_payload(e.id);
        if r.clicked() || r.drag_started() {
            actions.push(Action::Selectionner(e.id));
        }
        if let Some(p) = r.dnd_hover_payload::<IdEntite>()
            && *p != e.id
        {
            ui.painter().rect_stroke(
                r.rect,
                4.0,
                egui::Stroke::new(1.5, theme::couleur::ACCENT),
                egui::StrokeKind::Outside,
            );
        }
        if let Some(p) = r.dnd_release_payload::<IdEntite>()
            && *p != e.id
        {
            actions.push(Action::Reparenter(*p, Some(e.id)));
        }
        r.context_menu(|ui| {
            if ui.button(format!("{}  Monter", icones::FLECHE_HAUT)).clicked() {
                actions.push(Action::Deplacer(e.id, -1));
                ui.close();
            }
            if ui.button(format!("{}  Descendre", icones::FLECHE_BAS)).clicked() {
                actions.push(Action::Deplacer(e.id, 1));
                ui.close();
            }
            if e.parent.is_some() && ui.button("Mettre à la racine").clicked() {
                actions.push(Action::Reparenter(e.id, None));
                ui.close();
            }
            if ui
                .button(format!("{}  Dupliquer (Ctrl+D)", icones::COPIER))
                .clicked()
            {
                actions.push(Action::Dupliquer(e.id));
                ui.close();
            }
            if let Some(s) = &e.instance
                && ui
                    .button(format!("{}  Ouvrir la scène source", icones::DOSSIER_OUVERT))
                    .clicked()
            {
                actions.push(Action::OuvrirSource(s.clone()));
                ui.close();
            }
            ui.separator();
            if ui
                .button(format!("{}  Supprimer (Suppr)", icones::SUPPRIMER))
                .clicked()
            {
                actions.push(Action::Supprimer(e.id));
                ui.close();
            }
        });
    });
    // Guides fins : un trait vertical par niveau parent, au droit de son chevron.
    let rect = rangee.response.rect;
    for k in 0..profondeur {
        let x = rect.left() + k as f32 * RETRAIT + 9.0;
        ui.painter().line_segment(
            [egui::pos2(x, rect.top() - 1.0), egui::pos2(x, rect.bottom())],
            egui::Stroke::new(1.0, theme::couleur::BORD_FORT),
        );
    }
    if !replie {
        for &j in sous {
            ligne(ui, doc, enfants, j, profondeur + 1, replies, actions);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Inspecteur
// ---------------------------------------------------------------------------------------------------------------

/// Trois champs x / y / z côte à côte sur la largeur restante.
fn vec3(ui: &mut egui::Ui, v: &mut [f32; 3], vitesse: f64, min: f32, max: f32) -> bool {
    let mut change = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let largeur = ((ui.available_width() - 8.0) / 3.0).max(40.0);
        for (c, nom) in v.iter_mut().zip(["x ", "y ", "z "]) {
            change |= ui
                .add_sized(
                    [largeur, ui.spacing().interact_size.y],
                    egui::DragValue::new(c)
                        .speed(vitesse)
                        .range(min..=max)
                        .max_decimals(4)
                        .prefix(nom),
                )
                .changed();
        }
    });
    change
}

/// Bouton discret d'une ligne d'actions de l'inspecteur.
fn petit_bouton(ui: &mut egui::Ui, icone: &str, texte: &str) -> egui::Response {
    ui.add(egui::Button::new(format!("{icone}  {texte}")).small())
}

fn inspecteur(ui: &mut egui::Ui, ed: &mut Editeur) {
    let noms_scenes = ed.doc.liste.clone();
    let biblio = ed.biblio.as_ref();
    let mut ouvrir_choix_modele = false;
    let mut ouvrir_source = None;
    let Some(e) = ed.doc.selection_mut() else {
        theme::titre_panneau(ui, "Inspecteur", |_| {});
        theme::etat_vide(
            ui,
            icones::SELECTION,
            "Rien de sélectionné",
            "Cliquez une entité dans la hiérarchie ou dans la vue.",
        );
        return;
    };
    let avant = e.clone();

    // En-tête : icône du composant principal, nom modifiable, identifiant, visibilité.
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(icone(e))
                .size(20.0)
                .color(theme::couleur::ACCENT),
        );
        ui.add(
            egui::TextEdit::singleline(&mut e.nom)
                .char_limit(MAX_NOM)
                .font(theme::police_titre(15.0))
                .desired_width(f32::INFINITY),
        );
    });
    ui.horizontal(|ui| {
        theme::astuce(ui, format!("Identifiant {}", e.id));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.checkbox(&mut e.visible, "Visible");
        });
    });
    ui.add_space(theme::espace::S);

    theme::carte_repliable(
        ui,
        "transformation",
        icones::DEPLACER,
        "Transformation",
        false,
        |ui| {
            theme::reglage(ui, "Position (m)", |ui| {
                vec3(ui, &mut e.position, 0.05, -1.0e6, 1.0e6)
            });
            let q = Quat::from_array(e.rotation).normalize();
            let (y, x, z) = q.to_euler(EulerRot::YXZ);
            let mut angles = [y.to_degrees(), x.to_degrees(), z.to_degrees()];
            if theme::reglage(ui, "Rotation (°)", |ui| {
                vec3(ui, &mut angles, 0.5, -360.0, 360.0)
            }) {
                let [y, x, z] = angles.map(f32::to_radians);
                e.rotation = Quat::from_euler(EulerRot::YXZ, y, x, z).normalize().to_array();
            }
            theme::astuce(ui, "Rotation : x = lacet, y = tangage, z = roulis.");
            theme::reglage(ui, "Échelle", |ui| vec3(ui, &mut e.echelle, 0.01, 0.001, 1000.0));
            ui.horizontal(|ui| {
                if petit_bouton(ui, icones::FLECHE_BAS, "Au sol").clicked() {
                    e.position[1] = 0.0;
                }
                if petit_bouton(ui, icones::TOURNER, "Rotation nulle").clicked() {
                    e.rotation = [0.0, 0.0, 0.0, 1.0];
                }
                if petit_bouton(ui, icones::AJUSTER, "Échelle 1").clicked() {
                    e.echelle = [1.0; 3];
                }
            });
        },
    );

    // Modèle.
    if let Some(m) = e.modele.clone() {
        let retirer = theme::carte_repliable(ui, "modele", icones::OBJET, "Modèle", true, |ui| {
            match biblio.and_then(|b| b.chercher_id(&m)) {
                Some(o) => {
                    ui.label(egui::RichText::new(&o.nom).color(theme::couleur::TEXTE));
                    theme::astuce(ui, &o.fichier);
                }
                None => {
                    theme::message(
                        ui,
                        theme::Sens::Erreur,
                        format!("« {m} » absent de la bibliothèque"),
                    );
                }
            }
            if petit_bouton(ui, icones::BIBLIOTHEQUE, "Changer…").clicked() {
                ouvrir_choix_modele = true;
            }
        });
        if retirer {
            e.modele = None;
        }
    }

    // Lumière.
    if let Some(l) = &mut e.lumiere {
        let retirer = theme::carte_repliable(ui, "lumiere", icones::LUMIERE, "Lumière", true, |ui| {
            theme::reglage(ui, "Genre", |ui| {
                theme::segmente(
                    ui,
                    &mut l.genre,
                    &[
                        (
                            GenreLumiere::Point,
                            libelle_lumiere(GenreLumiere::Point),
                            "Lumière ponctuelle",
                        ),
                        (GenreLumiere::Spot, libelle_lumiere(GenreLumiere::Spot), "Spot"),
                        (
                            GenreLumiere::Soleil,
                            libelle_lumiere(GenreLumiere::Soleil),
                            "Lumière directionnelle",
                        ),
                    ],
                )
            });
            theme::reglage(ui, "Couleur", |ui| ui.color_edit_button_rgb(&mut l.couleur));
            let (unite, max) = if l.genre == GenreLumiere::Soleil {
                ("lux", MAX_LUX)
            } else {
                ("lm", MAX_LUMENS)
            };
            theme::curseur(ui, "Intensité", &mut l.intensite, 0.0..=max, unite, true);
            if l.genre != GenreLumiere::Soleil {
                theme::curseur(ui, "Portée", &mut l.portee, PORTEE.0..=PORTEE.1, "m", true);
            }
            if l.genre == GenreLumiere::Spot {
                theme::curseur(
                    ui,
                    "Demi-angle",
                    &mut l.angle_deg,
                    ANGLE_SPOT.0..=ANGLE_SPOT.1,
                    "°",
                    false,
                );
            }
            theme::reglage(ui, "Ombres", |ui| ui.checkbox(&mut l.ombres, ""));
        });
        if retirer {
            e.lumiere = None;
        }
    }

    // Caméra.
    if let Some(c) = &mut e.camera {
        let retirer = theme::carte_repliable(ui, "camera", icones::CAMERA, "Caméra", true, |ui| {
            theme::curseur(ui, "Champ vertical", &mut c.fov_deg, FOV.0..=FOV.1, "°", false);
            theme::reglage(ui, "Principale", |ui| ui.checkbox(&mut c.principale, ""))
                .on_hover_text("Caméra utilisée au lancement de la scène");
        });
        if retirer {
            e.camera = None;
        }
    }

    // Collision.
    if let Some(c) = &mut e.collision {
        let retirer = theme::carte_repliable(ui, "collision", icones::COLLISION, "Collision", true, |ui| {
            theme::reglage(ui, "Genre", |ui| {
                theme::segmente(
                    ui,
                    &mut c.genre,
                    &[
                        (GenreCollision::Statique, "Obstacle", "Bloque les corps"),
                        (
                            GenreCollision::Declencheur,
                            "Déclencheur",
                            "Signale une entrée, ne bloque pas",
                        ),
                    ],
                )
            });
            #[derive(Clone, Copy, PartialEq, Eq)]
            enum GenreForme {
                Boite,
                Sphere,
                Capsule,
            }
            let mut genre = match c.forme {
                Forme::Boite { .. } => GenreForme::Boite,
                Forme::Sphere { .. } => GenreForme::Sphere,
                Forme::Capsule { .. } => GenreForme::Capsule,
            };
            let change = theme::reglage(ui, "Forme", |ui| {
                theme::segmente(
                    ui,
                    &mut genre,
                    &[
                        (GenreForme::Boite, "Boîte", ""),
                        (GenreForme::Sphere, "Sphère", ""),
                        (GenreForme::Capsule, "Capsule", ""),
                    ],
                )
            });
            if change {
                c.forme = match genre {
                    GenreForme::Boite => Forme::Boite { taille: [1.0; 3] },
                    GenreForme::Sphere => Forme::Sphere { rayon: 0.5 },
                    GenreForme::Capsule => Forme::Capsule {
                        rayon: 0.4,
                        hauteur: 1.0,
                    },
                };
            }
            match &mut c.forme {
                Forme::Boite { taille } => {
                    theme::reglage(ui, "Dimensions (m)", |ui| {
                        vec3(ui, taille, 0.02, DIMENSION.0, DIMENSION.1)
                    });
                }
                Forme::Sphere { rayon } => {
                    theme::reglage(ui, "Rayon (m)", |ui| {
                        ui.add(
                            egui::DragValue::new(rayon)
                                .speed(0.02)
                                .range(DIMENSION.0..=DIMENSION.1),
                        )
                    });
                }
                Forme::Capsule { rayon, hauteur } => {
                    theme::reglage(ui, "Rayon (m)", |ui| {
                        ui.add(
                            egui::DragValue::new(rayon)
                                .speed(0.02)
                                .range(DIMENSION.0..=DIMENSION.1),
                        )
                    });
                    theme::reglage(ui, "Hauteur (m)", |ui| {
                        ui.add(egui::DragValue::new(hauteur).speed(0.02).range(0.0..=DIMENSION.1))
                    });
                }
            }
        });
        if retirer {
            e.collision = None;
        }
    }

    // Apparition.
    if let Some(a) = &mut e.apparition {
        let retirer = theme::carte_repliable(
            ui,
            "apparition",
            icones::APPARITION,
            "Point d'apparition",
            true,
            |ui| {
                theme::reglage(ui, "Groupe", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut a.groupe).desired_width(f32::INFINITY))
                });
                filtrer_ident(&mut a.groupe, false);
            },
        );
        if retirer {
            e.apparition = None;
        }
    }

    // Instance.
    if let Some(s) = e.instance.clone() {
        let retirer =
            theme::carte_repliable(ui, "instance", icones::PAQUET, "Instance de scène", true, |ui| {
                ui.label(egui::RichText::new(format!("{}  {s}", icones::SCENE)).color(theme::couleur::TEXTE));
                if !noms_scenes.contains(&s) {
                    theme::message(ui, theme::Sens::Erreur, "Scène introuvable dans le projet");
                }
                if petit_bouton(ui, icones::DOSSIER_OUVERT, "Ouvrir la source").clicked() {
                    ouvrir_source = Some(s.clone());
                }
            });
        if retirer {
            e.instance = None;
        }
    }

    // Comportements.
    comportements(ui, e, &mut ed.ui);

    // Ajouter un composant.
    ui.add_space(theme::espace::XS);
    let rep = theme::bouton_outil(ui, icones::AJOUTER, "Ajouter un composant", false);
    egui::Popup::menu(&rep).show(|ui| {
        let entree =
            |ui: &mut egui::Ui, icone: &str, texte: &str| ui.button(format!("{icone}  {texte}")).clicked();
        if e.modele.is_none() && entree(ui, icones::OBJET, "Modèle…") {
            ouvrir_choix_modele = true;
            ui.close();
        }
        if e.lumiere.is_none() && entree(ui, icones::LUMIERE, "Lumière") {
            e.lumiere = Some(Lumiere::defaut(GenreLumiere::Point));
            ui.close();
        }
        if e.camera.is_none() && entree(ui, icones::CAMERA, "Caméra") {
            e.camera = Some(CameraScene::default());
            ui.close();
        }
        if e.collision.is_none() && entree(ui, icones::COLLISION, "Collision") {
            e.collision = Some(Collision {
                forme: Forme::Boite { taille: [1.0; 3] },
                genre: GenreCollision::Statique,
            });
            ui.close();
        }
        if e.apparition.is_none() && entree(ui, icones::APPARITION, "Point d'apparition") {
            e.apparition = Some(Apparition::default());
            ui.close();
        }
        if e.comportements.len() < mcf_scene::format::MAX_COMPORTEMENTS
            && entree(ui, icones::REGLAGES, "Comportement")
        {
            e.comportements.push(Comportement {
                nom: "comportement".into(),
                parametres: BTreeMap::new(),
            });
            ui.close();
        }
    });

    let change = *e != avant;
    if change {
        ed.doc.toucher();
    }
    if ouvrir_choix_modele {
        ed.ui.choix_modele = Some(CibleModele::Remplacer);
    }
    if let Some(s) = ouvrir_source {
        if ed.doc.modifie || change {
            ed.ui.confirmation = Some(Confirmation::Ouvrir(s));
        } else {
            ed.doc.ouvrir(&s);
        }
    }
}

/// Une carte par comportement : nom du registre Rust du jeu, puis ses paramètres.
fn comportements(ui: &mut egui::Ui, e: &mut Entite, etat: &mut EtatUi) {
    let mut retirer = None;
    for (k, c) in e.comportements.iter_mut().enumerate() {
        let titre = format!("Comportement · {}", c.nom);
        let croix = theme::carte_repliable(ui, ("comportement", k), icones::REGLAGES, &titre, true, |ui| {
            theme::reglage(ui, "Nom", |ui| {
                ui.add(egui::TextEdit::singleline(&mut c.nom).desired_width(f32::INFINITY))
                    .on_hover_text("Un nom du registre Rust du jeu (aucun code dans la scène).")
            });
            filtrer_ident(&mut c.nom, false);
            if c.nom.is_empty() {
                c.nom = "comportement".into();
            }
            let mut a_retirer = None;
            for (cle, v) in c.parametres.iter_mut() {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(theme::LARGEUR_LIBELLE - 24.0, ui.spacing().interact_size.y),
                        egui::Sense::hover(),
                    );
                    ui.painter().text(
                        rect.left_center(),
                        egui::Align2::LEFT_CENTER,
                        cle,
                        egui::FontId::proportional(13.0),
                        theme::couleur::TEXTE_DOUX,
                    );
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(icones::FERMER).color(theme::couleur::TEXTE_FAIBLE),
                            )
                            .frame(false),
                        )
                        .on_hover_text("Retirer le paramètre")
                        .clicked()
                    {
                        a_retirer = Some(cle.clone());
                    }
                    match v {
                        Valeur::Booleen(b) => {
                            ui.checkbox(b, "");
                        }
                        Valeur::Nombre(x) => {
                            ui.add(egui::DragValue::new(x).speed(0.1));
                        }
                        Valeur::Texte(t) => {
                            ui.add(
                                egui::TextEdit::singleline(t)
                                    .char_limit(mcf_scene::format::MAX_TEXTE)
                                    .desired_width(f32::INFINITY),
                            );
                        }
                        Valeur::Vecteur(v) => {
                            vec3(ui, v, 0.05, -1.0e6, 1.0e6);
                        }
                    }
                });
            }
            if let Some(cle) = a_retirer {
                c.parametres.remove(&cle);
            }
            if c.parametres.len() < MAX_PARAMETRES {
                let (nom, genre) = etat.nouveau_param.entry(k).or_default();
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(nom)
                            .hint_text("nouveau paramètre")
                            .desired_width(110.0),
                    );
                    filtrer_ident(nom, false);
                    egui::ComboBox::from_id_salt("type")
                        .width(80.0)
                        .selected_text(match genre {
                            TypeValeur::Nombre => "nombre",
                            TypeValeur::Booleen => "oui/non",
                            TypeValeur::Texte => "texte",
                            TypeValeur::Vecteur => "vecteur",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(genre, TypeValeur::Nombre, "nombre");
                            ui.selectable_value(genre, TypeValeur::Booleen, "oui/non");
                            ui.selectable_value(genre, TypeValeur::Texte, "texte");
                            ui.selectable_value(genre, TypeValeur::Vecteur, "vecteur");
                        });
                    if ui
                        .add_enabled(
                            ident_sur(nom) && !c.parametres.contains_key(nom.as_str()),
                            egui::Button::new(icones::AJOUTER),
                        )
                        .on_hover_text("Ajouter le paramètre")
                        .clicked()
                    {
                        let v = match genre {
                            TypeValeur::Nombre => Valeur::Nombre(0.0),
                            TypeValeur::Booleen => Valeur::Booleen(false),
                            TypeValeur::Texte => Valeur::Texte(String::new()),
                            TypeValeur::Vecteur => Valeur::Vecteur([0.0; 3]),
                        };
                        c.parametres.insert(std::mem::take(nom), v);
                    }
                });
            }
        });
        if croix {
            retirer = Some(k);
        }
    }
    if let Some(k) = retirer {
        e.comportements.remove(k);
        etat.nouveau_param.clear();
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Fenêtres de choix
// ---------------------------------------------------------------------------------------------------------------

fn fenetre_modele(ctx: &egui::Context, ed: &mut Editeur, cam: Option<&Transform>) {
    let Some(cible) = ed.ui.choix_modele else {
        return;
    };
    let mut ouverte = true;
    let mut choisi: Option<(String, String)> = None;
    egui::Window::new("Bibliothèque : choisir un modèle")
        .open(&mut ouverte)
        .default_size(egui::vec2(440.0, 520.0))
        .show(ctx, |ui| {
            let Some(b) = &ed.biblio else {
                ui.label("Bibliothèque indisponible (voir la barre d'état).");
                return;
            };
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(icones::CHERCHER).color(theme::couleur::TEXTE_FAIBLE));
                ui.add(
                    egui::TextEdit::singleline(&mut ed.ui.recherche)
                        .hint_text("banc, lampadaire, caisse…")
                        .desired_width(260.0),
                );
            });
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if ed.ui.recherche.trim().is_empty() {
                        parcourir(ui, b, &mut ed.ui.section, &mut ed.ui.famille, &mut choisi);
                    } else {
                        let places = b.chercher(&ed.ui.recherche, 300);
                        if places.is_empty() {
                            ui.weak("Aucun résultat.");
                        }
                        for p in places {
                            if let Some(o) = b.objet(p) {
                                let famille = &b.sections[p.0].familles[p.1].nom;
                                if ui
                                    .selectable_label(false, format!("{}  ·  {famille}", o.nom))
                                    .on_hover_text(&o.fichier)
                                    .clicked()
                                {
                                    choisi = Some((o.id.clone(), o.nom.clone()));
                                }
                            }
                        }
                    }
                });
        });
    if let Some((id, nom)) = choisi {
        match cible {
            CibleModele::Ajouter => {
                let mut e = Entite::nouvelle(nom.chars().take(MAX_NOM).collect::<String>());
                e.position = point_vise(cam);
                e.modele = Some(id);
                ed.doc.ajouter(e);
            }
            CibleModele::Remplacer => {
                if let Some(e) = ed.doc.selection_mut() {
                    e.modele = Some(id);
                    ed.doc.toucher();
                }
            }
        }
        ouverte = false;
    }
    if !ouverte {
        ed.ui.choix_modele = None;
    }
}

/// Navigation section → famille → objets (sans recherche).
fn parcourir(
    ui: &mut egui::Ui,
    b: &Bibliotheque,
    section: &mut usize,
    famille: &mut usize,
    choisi: &mut Option<(String, String)>,
) {
    if b.sections.is_empty() {
        return;
    }
    *section = (*section).min(b.sections.len() - 1);
    let s = &b.sections[*section];
    egui::ComboBox::from_label("Section")
        .selected_text(format!("{} {}", s.icone, s.nom))
        .show_ui(ui, |ui| {
            for (i, s) in b.sections.iter().enumerate() {
                if ui
                    .selectable_value(section, i, format!("{} {}", s.icone, s.nom))
                    .clicked()
                {
                    *famille = 0;
                }
            }
        });
    let s = &b.sections[*section];
    if s.familles.is_empty() {
        return;
    }
    *famille = (*famille).min(s.familles.len() - 1);
    egui::ComboBox::from_label("Famille")
        .selected_text(&s.familles[*famille].nom)
        .show_ui(ui, |ui| {
            for (i, f) in s.familles.iter().enumerate() {
                ui.selectable_value(famille, i, &f.nom);
            }
        });
    ui.separator();
    for o in &s.familles[*famille].objets {
        if ui
            .selectable_label(false, &o.nom)
            .on_hover_text(&o.fichier)
            .clicked()
        {
            *choisi = Some((o.id.clone(), o.nom.clone()));
        }
    }
}

fn fenetre_instance(ctx: &egui::Context, ed: &mut Editeur, cam: Option<&Transform>) {
    if !ed.ui.choix_instance {
        return;
    }
    let mut ouverte = true;
    let mut choisi = None;
    egui::Window::new("Instancier une scène (prefab)")
        .open(&mut ouverte)
        .default_size(egui::vec2(320.0, 400.0))
        .show(ctx, |ui| {
            ui.small("La scène choisie devient le contenu de la nouvelle entité ; modifiez-la en ouvrant sa source.");
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for id in &ed.doc.liste {
                    if Some(id) == ed.doc.ouverte.as_ref() {
                        continue;
                    }
                    if ui.selectable_label(false, id).clicked() {
                        choisi = Some(id.clone());
                    }
                }
            });
        });
    if let Some(id) = choisi {
        let nom: String = id
            .rsplit('/')
            .next()
            .unwrap_or(&id)
            .chars()
            .take(MAX_NOM)
            .collect();
        let mut e = Entite::nouvelle(nom);
        e.position = point_vise(cam);
        e.instance = Some(id);
        ed.doc.ajouter(e);
        ouverte = false;
    }
    if !ouverte {
        ed.ui.choix_instance = false;
    }
}

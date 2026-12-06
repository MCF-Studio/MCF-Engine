//! Interface egui de l'éditeur d'interfaces : barre du haut (ajout d'éléments, vue), liste des interfaces,
//! hiérarchie (glisser pour reparenter), canevas (sélection, déplacement, poignées, magnétisme, zoom), inspecteur.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use mcf_scene::format::MAX_NOM;
use mcf_ui::format::{MAX_TEXTE, POLICE, action_sure, id_interface_sur};
use mcf_ui::projet::nom_image_propose;
use mcf_ui::{
    Alignement, AlignementTexte, Barre, Bouton, Case, Choix, Contenu, Couleur, Curseur, Disposition, Element,
    Filtre, IdEntite, ImageUi, Interface, Onglets, Panneau, Saisie as ChampSaisie, Sens, Texte, Vertical,
};

use super::document::Document;
use super::vue::Canevas;
use super::{Editeur, Saisie};
use crate::{icones, theme};

const ACCENT: egui::Color32 = theme::couleur::ACCENT;
const SURVOL: egui::Color32 = theme::couleur::ACCENT_CLAIR;
const ERREUR: egui::Color32 = theme::couleur::ERREUR;

/// Épaisseur des règles du canevas (px d'écran).
const EPAISSEUR_REGLE: f32 = 20.0;
/// Écart entre deux points du motif de fond du canevas (px d'écran).
const PAS_MOTIF: f32 = 24.0;
/// Limites du zoom du canevas.
const ZOOM_MIN: f32 = 0.05;
const ZOOM_MAX: f32 = 8.0;
/// Aide des gestes du canevas (bulle « ? » des commandes du canevas).
const AIDE_GESTES: &str = "Glisser : déplacer\nPoignées : redimensionner\nFlèches : 1 px (Maj : 10 px)\n\
                           Molette : zoom\nClic milieu ou droit : défiler\nAlt en glissant : sans magnétisme\n\
                           Ctrl+C / Ctrl+V : copier / coller\nCtrl+D : dupliquer\nSuppr : supprimer";

/// Bords tenus par une poignée de redimensionnement.
const GAUCHE: u8 = 1;
const DROITE: u8 = 2;
const HAUT: u8 = 4;
const BAS: u8 = 8;

/// Résolutions de référence proposées.
const RESOLUTIONS: [([u32; 2], &str); 6] = [
    ([1920, 1080], "1920 × 1080 (Full HD)"),
    ([2560, 1440], "2560 × 1440 (QHD)"),
    ([1280, 720], "1280 × 720 (HD)"),
    ([1366, 768], "1366 × 768 (portable)"),
    ([1080, 1920], "1080 × 1920 (portrait)"),
    ([1024, 768], "1024 × 768 (4:3)"),
];

/// Confirmation en attente.
#[derive(Clone, PartialEq, Eq)]
enum Confirmation {
    /// Ouvrir une autre interface alors que la courante est modifiée.
    Ouvrir(String),
    /// Mettre l'interface ouverte à la corbeille.
    Supprimer,
}

/// Geste de souris en cours sur le canevas.
struct Geste {
    /// Élément manipulé.
    id: IdEntite,
    /// 0 : déplacement ; sinon bords tenus (`GAUCHE | HAUT`…).
    bords: u8,
    /// Élément au début du geste.
    depart: Element,
    /// Rectangle au début du geste (px de la référence).
    rect: egui::Rect,
}

/// État de l'interface egui.
pub struct EtatUi {
    zoom: f32,
    decalage: egui::Vec2,
    ajuster: bool,
    grille: bool,
    pas_grille: f32,
    magnetisme: bool,
    contours: bool,
    geste: Option<Geste>,
    guides: Vec<(bool, f32)>,
    nouvel_id: String,
    autre_id: String,
    confirmation: Option<Confirmation>,
    replies: HashSet<IdEntite>,
    /// Largeur de la boîte des commandes du canevas à l'image précédente (son fond bloque les gestes du canevas).
    largeur_commandes: f32,
}

impl Default for EtatUi {
    fn default() -> Self {
        Self {
            zoom: 0.5,
            decalage: egui::Vec2::ZERO,
            ajuster: true,
            grille: true,
            pas_grille: 8.0,
            magnetisme: true,
            contours: true,
            geste: None,
            guides: Vec::new(),
            nouvel_id: String::new(),
            autre_id: String::new(),
            confirmation: None,
            replies: HashSet::new(),
            largeur_commandes: 0.0,
        }
    }
}

/// Garde les caractères admis dans un identifiant d'interface (`a-z 0-9 _ - /`), en minuscules.
fn filtrer_ident(s: &mut String) {
    let propre: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c == ' ' { '_' } else { c })
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '/'))
        .take(200)
        .collect();
    if *s != propre {
        *s = propre;
    }
}

/// Garde les caractères admis dans une action (`a-z 0-9 _ - .`).
fn filtrer_action(s: &mut String) {
    let propre: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c == ' ' { '_' } else { c })
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.'))
        .take(64)
        .collect();
    if *s != propre {
        *s = propre;
    }
}

/// Retire les caractères de contrôle (sauf retour à la ligne et tabulation si `multiligne`) et borne la longueur.
fn nettoyer(s: &mut String, max: usize, multiligne: bool) {
    let propre: String = s
        .chars()
        .filter(|&c| !c.is_control() || (multiligne && (c == '\n' || c == '\t')))
        .take(max)
        .collect();
    if *s != propre {
        *s = propre;
    }
}

/// L'élément est placé par un panneau en colonne ou en ligne (pas d'ancre ni de position).
fn place_par_parent(i: &Interface, e: &Element) -> bool {
    e.remplir.is_none()
        && e.parent.and_then(|p| i.element(p)).is_some_and(
            |p| matches!(&p.contenu, Contenu::Panneau(pa) if pa.disposition != Disposition::Libre),
        )
}

/// Décale l'élément sélectionné de `d` px (flèches du clavier).
pub fn decaler_selection(doc: &mut Document, d: [f32; 2]) {
    let Some(id) = doc.selection else { return };
    let Some(e) = doc.interface.element(id) else {
        return;
    };
    if place_par_parent(&doc.interface, e) {
        return;
    }
    let Some(e) = doc.interface.element_mut(id) else {
        return;
    };
    if let Some(m) = &mut e.remplir {
        m[0] += d[0];
        m[2] -= d[0];
        m[1] += d[1];
        m[3] -= d[1];
    } else {
        e.position[0] += d[0];
        e.position[1] += d[1];
    }
    doc.toucher();
}

pub fn interface(
    mut contexts: EguiContexts,
    mut ed: ResMut<Editeur>,
    mut saisie: ResMut<Saisie>,
    canevas: Option<Res<Canevas>>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let ed = &mut *ed;
    let mut racine = egui::Ui::new(
        ctx.clone(),
        "racine".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(crate::moteur::zone(&ctx)),
    );
    saisie.sur_canevas = false;

    if ed.apercu.actif {
        egui::Panel::top("apercu")
            .frame(theme::cadre_barre_outils().inner_margin(egui::Margin::symmetric(10, 6)))
            .show_separator_line(false)
            .show(&mut racine, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{}  Aperçu", icones::LECTURE))
                            .font(theme::police_titre(13.5))
                            .color(theme::couleur::ACCENT),
                    );
                    theme::separateur_vertical(ui);
                    ui.label(
                        egui::RichText::new(
                            "Survolez et cliquez les boutons : ils envoient leur action au jeu.",
                        )
                        .color(theme::couleur::TEXTE_DOUX),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::bouton_outil(ui, icones::FERMER, "Revenir à l'édition", false)
                            .on_hover_text("Échap")
                            .clicked()
                        {
                            ed.apercu.basculer = true;
                        }
                    });
                });
                for ligne in ed.apercu.journal.iter().rev() {
                    ui.label(
                        egui::RichText::new(ligne)
                            .monospace()
                            .size(12.0)
                            .color(theme::couleur::TEXTE_FAIBLE),
                    );
                }
            });
    } else {
        barre_haut(&mut racine, ed);
        theme::barre_etat(&mut racine, &ed.doc.message, ed.doc.erreur);
        egui::Panel::left("interfaces")
            .frame(theme::cadre_panneau())
            .resizable(true)
            .default_size(290.0)
            .size_range(240.0..=480.0)
            .show(&mut racine, |ui| {
                liste_interfaces(ui, ed);
                ui.separator();
                palette(ui, ed);
                ui.separator();
                hierarchie(ui, ed);
            });
        egui::Panel::right("inspecteur")
            .frame(theme::cadre_panneau())
            .resizable(true)
            .default_size(330.0)
            .size_range(260.0..=520.0)
            .show(&mut racine, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| inspecteur(ui, ed, canevas.as_deref()));
            });
        if let Some(c) = canevas.as_deref() {
            let mut zone =
                racine.new_child(egui::UiBuilder::new().max_rect(racine.available_rect_before_wrap()));
            saisie.sur_canevas = vue_canevas(&mut zone, ed, c);
        }
        fenetre_confirmation(&ctx, ed);
    }

    saisie.clavier_ui = ctx.egui_wants_keyboard_input();
    // Fin de geste : souris relâchée et aucune saisie en cours → un instantané pour annuler.
    if !ctx.input(|i| i.pointer.any_down()) && !saisie.clavier_ui {
        ed.ui.geste = None;
        ed.ui.guides.clear();
        ed.doc.valider_geste();
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Barre du haut
// ---------------------------------------------------------------------------------------------------------------

fn barre_haut(racine: &mut egui::Ui, ed: &mut Editeur) {
    egui::Panel::top("haut")
        .frame(theme::cadre_barre_outils())
        .exact_size(theme::HAUTEUR_BARRE_OUTILS)
        .show_separator_line(false)
        .show(racine, |ui| {
            theme::rangee_barre(ui, theme::HAUTEUR_BARRE_OUTILS, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let ouverte = ed.doc.ouverte.is_some();
                match &ed.doc.ouverte {
                    Some(id) => {
                        theme::nom_document(ui, id, ed.doc.modifie);
                    }
                    None => {
                        ui.label(
                            egui::RichText::new("Aucune interface ouverte")
                                .color(theme::couleur::TEXTE_FAIBLE),
                        );
                    }
                }
                ui.add_space(theme::espace::XS);
                if ui
                    .add_enabled_ui(ed.doc.peut_annuler(), |ui| {
                        theme::bouton_outil(ui, icones::ANNULER, "", false)
                    })
                    .inner
                    .on_hover_text("Annuler (Ctrl+Z)")
                    .clicked()
                {
                    ed.doc.annuler();
                }
                if ui
                    .add_enabled_ui(ed.doc.peut_refaire(), |ui| {
                        theme::bouton_outil(ui, icones::REFAIRE, "", false)
                    })
                    .inner
                    .on_hover_text("Refaire (Ctrl+Y)")
                    .clicked()
                {
                    ed.doc.refaire();
                }
                if ui
                    .add_enabled_ui(ouverte, |ui| {
                        theme::bouton_outil(ui, icones::ENREGISTRER, "", false)
                    })
                    .inner
                    .on_hover_text("Enregistrer (Ctrl+S)")
                    .clicked()
                {
                    ed.doc.enregistrer();
                }
                // Grille, magnétisme, contours et zoom : en bas à droite du canevas (`commandes_canevas`).
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui
                        .add_enabled_ui(ouverte, |ui| theme::bouton_principal(ui, "Aperçu"))
                        .inner
                        .on_hover_text(
                            "Ctrl+P : l'interface en plein écran, boutons actifs, à l'échelle de la fenêtre",
                        )
                        .clicked()
                    {
                        ed.apercu.basculer = true;
                    }
                });
            });
        });
}

/// Palette des éléments : tuiles qui ajoutent au centre du panneau sélectionné (ou à côté de l'élément sélectionné,
/// ou de l'écran).
fn palette(ui: &mut egui::Ui, ed: &mut Editeur) {
    theme::titre_section(
        ui,
        "Ajouter",
        Some(
            "Ajoute au centre du panneau sélectionné, ou à côté de l'élément sélectionné, ou au centre de l'écran.",
        ),
    );
    if ed.doc.ouverte.is_none() {
        theme::astuce(ui, "Ouvrez ou créez une interface pour y ajouter des éléments.");
        return;
    }
    #[derive(Clone, Copy)]
    enum Ajout {
        Element(&'static str, fn() -> Contenu),
        Liste,
    }
    let elements: [(usize, &str, &str, &str); 11] = [
        (
            0,
            icones::PANNEAU,
            "Panneau",
            "Conteneur, fond, bordure ; range ses enfants",
        ),
        (1, icones::TEXTE, "Texte", "Texte simple ou dynamique"),
        (
            2,
            icones::BASCULE,
            "Bouton",
            "Bouton qui envoie une action au jeu",
        ),
        (3, icones::IMAGE, "Image", "Image du projet"),
        (4, icones::BARRE, "Barre", "Jauge (vie, faim, chargement…)"),
        (5, icones::SAISIE, "Saisie", "Champ de saisie de texte"),
        (6, icones::CASE, "Case", "Case à cocher"),
        (7, icones::CURSEURS, "Curseur", "Curseur de valeur"),
        (8, icones::CHOIX, "Choix", "Liste de choix déroulante"),
        (9, icones::ONGLETS, "Onglets", "Barre d'onglets"),
        (
            10,
            icones::DEFILER,
            "Liste",
            "Panneau en colonne qui défile à la molette, avec 8 lignes d'exemple",
        ),
    ];
    let ajouts: [Ajout; 11] = [
        Ajout::Element("Panneau", || Contenu::Panneau(Panneau::default())),
        Ajout::Element("Texte", || Contenu::Texte(Texte::default())),
        Ajout::Element("Bouton", || Contenu::Bouton(Bouton::default())),
        Ajout::Element("Image", || Contenu::Image(ImageUi::default())),
        Ajout::Element("Barre", || Contenu::Barre(Barre::default())),
        Ajout::Element("Saisie", || Contenu::Saisie(ChampSaisie::default())),
        Ajout::Element("Case", || Contenu::Case(Case::default())),
        Ajout::Element("Curseur", || Contenu::Curseur(Curseur::default())),
        Ajout::Element("Choix", || Contenu::Choix(Choix::default())),
        Ajout::Element("Onglets", || Contenu::Onglets(Onglets::default())),
        Ajout::Liste,
    ];
    if let Some(i) = theme::tuiles(ui, &elements, |_| false, 70.0) {
        let parent = ed.doc.parent_pour_ajout();
        match ajouts[i] {
            Ajout::Element(nom, contenu) => ed.doc.ajouter(Element::nouveau(nom, contenu()), parent),
            Ajout::Liste => ed.doc.ajouter_liste(parent),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Liste des interfaces et hiérarchie
// ---------------------------------------------------------------------------------------------------------------

fn liste_interfaces(ui: &mut egui::Ui, ed: &mut Editeur) {
    theme::titre_panneau(ui, "Interfaces", |_| {});
    if ed.doc.projet.is_none() {
        ui.colored_label(ERREUR, "Projet non ouvert (voir la barre d'état).");
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("liste")
        .max_height(180.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if ed.doc.liste.is_empty() {
                ui.weak("Aucune interface : créez-en une ci-dessous.");
            }
            for id in ed.doc.liste.clone() {
                let ouverte = ed.doc.ouverte.as_deref() == Some(id.as_str());
                if ui.add(egui::Button::selectable(ouverte, &id)).clicked() && !ouverte {
                    if ed.doc.modifie {
                        ed.ui.confirmation = Some(Confirmation::Ouvrir(id));
                    } else {
                        ed.doc.ouvrir(&id);
                        ed.ui.ajuster = true;
                    }
                }
            }
        });
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(&mut ed.ui.nouvel_id)
                .hint_text("menus/principal")
                .desired_width(150.0),
        );
        filtrer_ident(&mut ed.ui.nouvel_id);
        let valide = id_interface_sur(&ed.ui.nouvel_id);
        let entree = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.add_enabled(valide, egui::Button::new("➕ Créer")).clicked() || (entree && valide) {
            if ed.doc.modifie {
                ed.doc.enregistrer();
            }
            let id = std::mem::take(&mut ed.ui.nouvel_id);
            ed.doc.creer(&id);
            ed.ui.ajuster = true;
        }
    });
    if ed.doc.ouverte.is_some() {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut ed.ui.autre_id)
                    .hint_text("autre identifiant")
                    .desired_width(150.0),
            );
            filtrer_ident(&mut ed.ui.autre_id);
            let valide = id_interface_sur(&ed.ui.autre_id);
            if ui
                .add_enabled(valide, egui::Button::new("Renommer"))
                .on_hover_text("Enregistre puis renomme l'interface ouverte")
                .clicked()
            {
                let id = std::mem::take(&mut ed.ui.autre_id);
                ed.doc.renommer_fichier(&id);
            }
            if ui
                .add_enabled(valide, egui::Button::new("Dupliquer"))
                .on_hover_text("Copie l'interface enregistrée sous ce nouvel identifiant")
                .clicked()
            {
                let id = std::mem::take(&mut ed.ui.autre_id);
                ed.doc.dupliquer_fichier(&id);
            }
        });
        if ui.button("🗑 Mettre à la corbeille").clicked() {
            ed.ui.confirmation = Some(Confirmation::Supprimer);
        }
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
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| match &c {
            Confirmation::Ouvrir(id) => {
                ui.label("L'interface ouverte a des modifications non enregistrées.");
                ui.horizontal(|ui| {
                    if ui.button("Enregistrer puis ouvrir").clicked() {
                        ed.doc.enregistrer();
                        if !ed.doc.erreur {
                            ed.doc.ouvrir(id);
                            ed.ui.ajuster = true;
                        }
                        fermer = true;
                    }
                    if ui.button("Abandonner les modifications").clicked() {
                        ed.doc.ouvrir(id);
                        ed.ui.ajuster = true;
                        fermer = true;
                    }
                    if ui.button("Annuler").clicked() {
                        fermer = true;
                    }
                });
            }
            Confirmation::Supprimer => {
                ui.label("Mettre l'interface ouverte à la corbeille du projet (.corbeille/) ?");
                ui.horizontal(|ui| {
                    if ui.button("Oui, à la corbeille").clicked() {
                        ed.doc.supprimer_fichier();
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

/// Actions décidées pendant le dessin de la hiérarchie, appliquées ensuite.
enum Action {
    Selectionner(IdEntite),
    Reparenter(IdEntite, Option<IdEntite>),
    Deplacer(IdEntite, i32),
    Plan(IdEntite, bool),
    Supprimer(IdEntite),
    Dupliquer(IdEntite),
    Replier(IdEntite),
    Visible(IdEntite),
}

fn icone(e: &Element) -> &'static str {
    match e.contenu {
        Contenu::Panneau(_) => "▣",
        Contenu::Texte(_) => "🔤",
        Contenu::Bouton(_) => "🔘",
        Contenu::Image(_) => "🖼",
        Contenu::Barre(_) => "📊",
        Contenu::Saisie(_) => "✏",
        Contenu::Case(_) => "☑",
        Contenu::Curseur(_) => "↔",
        Contenu::Choix(_) => "🔽",
        Contenu::Onglets(_) => "📁",
    }
}

fn hierarchie(ui: &mut egui::Ui, ed: &mut Editeur) {
    theme::titre_section(ui, "Hiérarchie", None);
    ui.small("Glisser une ligne sur un panneau pour l'y ranger ; le dernier est dessiné devant.");
    let doc = &ed.doc;
    let mut enfants: HashMap<Option<IdEntite>, Vec<usize>> = HashMap::new();
    for (i, e) in doc.interface.elements.iter().enumerate() {
        enfants.entry(e.parent).or_default().push(i);
    }
    let mut actions = Vec::new();
    egui::ScrollArea::vertical()
        .id_salt("hierarchie")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if doc.interface.elements.is_empty() {
                ui.weak("Interface vide : ajoutez un panneau, un texte ou un bouton (barre du haut).");
            }
            for &i in enfants.get(&None).map(Vec::as_slice).unwrap_or(&[]) {
                ligne(ui, doc, &enfants, i, 0, &ed.ui.replies, &mut actions);
            }
            let reste = ui.allocate_response(
                egui::vec2(ui.available_width(), ui.available_height().max(40.0)),
                egui::Sense::hover(),
            );
            if reste.dnd_hover_payload::<IdEntite>().is_some() {
                ui.painter().rect_stroke(
                    reste.rect,
                    2.0,
                    egui::Stroke::new(1.0, egui::Color32::GRAY),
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
                if ed.doc.reparenter(id, parent) {
                    // L'élément garde ses réglages ; recentré dans son nouveau parent pour rester visible.
                    if let Some(e) = ed.doc.interface.element_mut(id)
                        && e.remplir.is_none()
                    {
                        e.ancre = [0.5, 0.5];
                        e.position = [0.0, 0.0];
                    }
                }
            }
            Action::Deplacer(id, sens) => ed.doc.deplacer_parmi_freres(id, sens),
            Action::Plan(id, devant) => ed.doc.premier_plan(id, devant),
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
            Action::Visible(id) => {
                if let Some(e) = ed.doc.interface.element_mut(id) {
                    e.visible = !e.visible;
                    ed.doc.toucher();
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
    let e = &doc.interface.elements[i];
    let sous = enfants.get(&Some(e.id)).map(Vec::as_slice).unwrap_or(&[]);
    let replie = replies.contains(&e.id);
    ui.horizontal(|ui| {
        ui.add_space(profondeur as f32 * 14.0);
        if sous.is_empty() {
            ui.add_space(18.0);
        } else if ui.small_button(if replie { "+" } else { "−" }).clicked() {
            actions.push(Action::Replier(e.id));
        }
        if ui
            .small_button(if e.visible { "👁" } else { "—" })
            .on_hover_text("Afficher / masquer")
            .clicked()
        {
            actions.push(Action::Visible(e.id));
        }
        let texte = format!("{} {}", icone(e), e.nom);
        let r = ui.add(
            egui::Button::selectable(doc.selection == Some(e.id), texte).sense(egui::Sense::click_and_drag()),
        );
        r.dnd_set_drag_payload(e.id);
        if r.clicked() || r.drag_started() {
            actions.push(Action::Selectionner(e.id));
        }
        let panneau = matches!(e.contenu, Contenu::Panneau(_));
        if panneau
            && let Some(p) = r.dnd_hover_payload::<IdEntite>()
            && *p != e.id
        {
            ui.painter().rect_stroke(
                r.rect,
                2.0,
                egui::Stroke::new(1.5, ACCENT),
                egui::StrokeKind::Outside,
            );
        }
        if let Some(p) = r.dnd_release_payload::<IdEntite>()
            && *p != e.id
        {
            // Déposé sur un panneau : dedans ; sur autre chose : à côté (même parent).
            let parent = if panneau { Some(e.id) } else { e.parent };
            actions.push(Action::Reparenter(*p, parent));
        }
        r.context_menu(|ui| {
            for (libelle, action) in [
                ("Monter (derrière)", Action::Deplacer(e.id, -1)),
                ("Descendre (devant)", Action::Deplacer(e.id, 1)),
                ("Premier plan", Action::Plan(e.id, true)),
                ("Arrière-plan", Action::Plan(e.id, false)),
                ("Dupliquer (Ctrl+D)", Action::Dupliquer(e.id)),
                ("Supprimer (Suppr)", Action::Supprimer(e.id)),
            ] {
                if ui.button(libelle).clicked() {
                    actions.push(action);
                    ui.close();
                }
            }
            if e.parent.is_some() && ui.button("Sortir à la racine").clicked() {
                actions.push(Action::Reparenter(e.id, None));
                ui.close();
            }
        });
    });
    if !replie {
        for &j in sous {
            ligne(ui, doc, enfants, j, profondeur + 1, replies, actions);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Canevas
// ---------------------------------------------------------------------------------------------------------------

/// Rectangle du parent d'un élément (px de la référence) : celui de l'écran pour une racine.
fn rect_parent(i: &Interface, c: &Canevas, e: &Element) -> egui::Rect {
    let ecran = egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(i.reference[0] as f32, i.reference[1] as f32),
    );
    e.parent.and_then(|p| c.rects.get(&p).copied()).unwrap_or(ecran)
}

/// Lignes d'accroche (verticales, horizontales) pour un élément : bords et centre du parent et des frères visibles.
fn lignes_accroche(i: &Interface, c: &Canevas, e: &Element) -> (Vec<f32>, Vec<f32>) {
    let p = rect_parent(i, c, e);
    let mut xs = vec![p.min.x, p.center().x, p.max.x];
    let mut ys = vec![p.min.y, p.center().y, p.max.y];
    for f in i
        .enfants(e.parent)
        .filter(|f| f.id != e.id && c.visibles.contains(&f.id))
    {
        if let Some(r) = c.rects.get(&f.id) {
            xs.extend([r.min.x, r.center().x, r.max.x]);
            ys.extend([r.min.y, r.center().y, r.max.y]);
        }
    }
    (xs, ys)
}

/// Accroche une valeur à la ligne la plus proche (à moins de `seuil`), sinon à la grille (`pas` > 0). Rend la
/// correction et la ligne retenue.
fn accrocher(valeurs: &[f32], lignes: &[f32], seuil: f32, pas: f32) -> (f32, Option<f32>) {
    let mut meilleur: Option<(f32, f32)> = None;
    for &v in valeurs {
        for &l in lignes {
            let d = l - v;
            if d.abs() <= seuil && meilleur.is_none_or(|(m, _)| d.abs() < m.abs()) {
                meilleur = Some((d, l));
            }
        }
    }
    match meilleur {
        Some((d, l)) => (d, Some(l)),
        None if pas > 0.0 => {
            let v = valeurs[0];
            ((v / pas).round() * pas - v, None)
        }
        None => (0.0, None),
    }
}

/// Dessine le canevas et gère la souris. Rend vrai si la souris est au-dessus.
fn vue_canevas(ui: &mut egui::Ui, ed: &mut Editeur, c: &Canevas) -> bool {
    let zone = ui.available_rect_before_wrap();
    let reponse = ui.allocate_rect(zone, egui::Sense::click_and_drag());
    // Surface utile : sous la règle du haut, à droite de la règle de gauche.
    let utile = egui::Rect::from_min_max(zone.min + egui::vec2(EPAISSEUR_REGLE, EPAISSEUR_REGLE), zone.max);
    let taille = egui::vec2(c.taille[0] as f32, c.taille[1] as f32);
    if ed.ui.ajuster && utile.width() > 120.0 && utile.height() > 160.0 {
        // Marges : 32 px de chaque côté, et la place des commandes du canevas en bas.
        ed.ui.zoom = ((utile.width() - 64.0) / taille.x)
            .min((utile.height() - 112.0) / taille.y)
            .clamp(ZOOM_MIN, ZOOM_MAX);
        ed.ui.decalage = egui::Vec2::ZERO;
        ed.ui.ajuster = false;
    }
    // Zoom à la molette autour du pointeur, défilement au clic milieu ou droit.
    if reponse.hovered() {
        let (molette, pointeur) = ui.input(|i| (i.smooth_scroll_delta.y, i.pointer.hover_pos()));
        if molette != 0.0
            && let Some(p) = pointeur
        {
            let avant = ed.ui.zoom;
            let apres = (avant * bevy::math::ops::exp(molette * 0.0015)).clamp(ZOOM_MIN, ZOOM_MAX);
            let origine = utile.center() + ed.ui.decalage - taille * avant / 2.0;
            let point = (p - origine) / avant;
            let nouvelle = p - point * apres;
            ed.ui.decalage = nouvelle - utile.center() + taille * apres / 2.0;
            ed.ui.zoom = apres;
        }
    }
    if reponse.dragged_by(egui::PointerButton::Middle) || reponse.dragged_by(egui::PointerButton::Secondary) {
        ed.ui.decalage += reponse.drag_delta();
    }
    let zoom = ed.ui.zoom;
    let origine = utile.center() + ed.ui.decalage - taille * zoom / 2.0;
    let vers_ecran = |p: egui::Pos2| origine + p.to_vec2() * zoom;
    let rect_ecran = |r: egui::Rect| egui::Rect::from_min_max(vers_ecran(r.min), vers_ecran(r.max));
    let vers_canevas = |p: egui::Pos2| ((p - origine) / zoom).to_pos2();

    let peintre = ui.painter_at(zone);
    fond_canevas(&peintre, utile, origine);
    let cadre = egui::Rect::from_min_size(origine, taille * zoom);
    // Ombre portée de l'écran de référence : il est « posé » sur le fond.
    peintre.add(
        egui::Shadow {
            offset: [0, 10],
            blur: 36,
            spread: 2,
            color: egui::Color32::from_black_alpha(160),
        }
        .as_shape(cadre, 2),
    );
    peintre.image(
        c.texture,
        cadre,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
    peintre.rect_stroke(
        cadre,
        0.0,
        egui::Stroke::new(1.0, theme::couleur::BORD_FORT),
        egui::StrokeKind::Outside,
    );
    if ed.doc.ouverte.is_none() {
        peintre.text(
            cadre.center(),
            egui::Align2::CENTER_CENTER,
            "Créez ou ouvrez une interface (à gauche)",
            theme::police_titre(18.0),
            theme::couleur::TEXTE_DOUX,
        );
        regles(&peintre, zone, origine, zoom, None, None);
        return reponse.hovered();
    }
    if ed.ui.grille && ed.ui.pas_grille * zoom >= 6.0 {
        let trait_ = egui::Stroke::new(1.0, egui::Color32::from_white_alpha(14));
        let mut x = 0.0;
        while x <= taille.x {
            let s = origine.x + x * zoom;
            peintre.line_segment([egui::pos2(s, cadre.min.y), egui::pos2(s, cadre.max.y)], trait_);
            x += ed.ui.pas_grille;
        }
        let mut y = 0.0;
        while y <= taille.y {
            let s = origine.y + y * zoom;
            peintre.line_segment([egui::pos2(cadre.min.x, s), egui::pos2(cadre.max.x, s)], trait_);
            y += ed.ui.pas_grille;
        }
    }

    let ordre = ed.doc.interface.ordre_parents_dabord().unwrap_or_default();
    // Élément visible le plus en avant sous un point (px de la référence).
    let sous = |p: egui::Pos2| -> Option<IdEntite> {
        ordre
            .iter()
            .rev()
            .map(|&i| &ed.doc.interface.elements[i])
            .find_map(|e| {
                (c.visibles.contains(&e.id) && c.rects.get(&e.id).is_some_and(|r| r.contains(p)))
                    .then_some(e.id)
            })
    };
    let pointeur = ui.input(|i| i.pointer.hover_pos()).filter(|p| zone.contains(*p));
    let survole = pointeur.and_then(|p| sous(vers_canevas(p)));

    // Poignées de l'élément sélectionné (écran).
    let poignees = |r: egui::Rect| -> [(u8, egui::Pos2); 8] {
        let (c, m) = (r.center(), r);
        [
            (GAUCHE | HAUT, m.left_top()),
            (HAUT, egui::pos2(c.x, m.min.y)),
            (DROITE | HAUT, m.right_top()),
            (DROITE, egui::pos2(m.max.x, c.y)),
            (DROITE | BAS, m.right_bottom()),
            (BAS, egui::pos2(c.x, m.max.y)),
            (GAUCHE | BAS, m.left_bottom()),
            (GAUCHE, egui::pos2(m.min.x, c.y)),
        ]
    };
    let selection = ed
        .doc
        .selection
        .and_then(|id| Some((id, *c.rects.get(&id)?)))
        .filter(|(id, _)| ed.doc.interface.element(*id).is_some());
    let poignee_sous = |p: egui::Pos2| -> Option<u8> {
        let (_, r) = selection?;
        poignees(rect_ecran(r))
            .into_iter()
            .find(|(_, q)| (*q - p).length() <= 7.0)
            .map(|(b, _)| b)
    };
    if let Some(p) = pointeur
        && ed.ui.geste.is_none()
    {
        match poignee_sous(p) {
            Some(b) if b == GAUCHE | HAUT || b == DROITE | BAS => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe)
            }
            Some(b) if b == DROITE | HAUT || b == GAUCHE | BAS => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNeSw)
            }
            Some(GAUCHE | DROITE) => ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal),
            Some(_) => ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical),
            None => {}
        }
    }

    // Début de geste : poignée de la sélection, sinon élément sous le pointeur, sinon désélection.
    if reponse.drag_started_by(egui::PointerButton::Primary)
        && let Some(depart) = ui.input(|i| i.pointer.press_origin())
    {
        let (id, bords) = match poignee_sous(depart) {
            Some(b) => (selection.map(|(id, _)| id), b),
            None => (sous(vers_canevas(depart)), 0),
        };
        ed.doc.selection = id;
        ed.ui.geste = id.and_then(|id| {
            let e = ed.doc.interface.element(id)?.clone();
            if bords == 0 && place_par_parent(&ed.doc.interface, &e) {
                ed.doc.info(format!("« {} » est placé par son panneau (colonne ou ligne) : changez son ordre dans la hiérarchie.", e.nom));
                return None;
            }
            Some(Geste {
                id,
                bords,
                rect: *c.rects.get(&id)?,
                depart: e,
            })
        });
    } else if reponse.clicked_by(egui::PointerButton::Primary) {
        ed.doc.selection = pointeur.and_then(|p| sous(vers_canevas(p)));
    }

    if reponse.dragged_by(egui::PointerButton::Primary)
        && let Some(g) = &ed.ui.geste
        && let (Some(depart), Some(p)) = ui.input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()))
        // Un clic qui tremble n'est pas un geste : sans ce seuil, le magnétisme recalait l'élément sur la grille.
        && (p - depart).length() >= 3.0
    {
        let delta = (p - depart) / zoom;
        let libre = ui.input(|i| i.modifiers.alt) || !ed.ui.magnetisme;
        let pas = if ed.ui.grille && !libre {
            ed.ui.pas_grille
        } else {
            0.0
        };
        let seuil = if libre { -1.0 } else { 6.0 / zoom };
        let (xs, ys) = lignes_accroche(&ed.doc.interface, c, &g.depart);
        let mut guides = Vec::new();
        let mut e = g.depart.clone();
        let r0 = g.rect;
        let dans_flux = place_par_parent(&ed.doc.interface, &g.depart);
        if g.bords == 0 {
            let min = r0.min + delta;
            let l = r0.width();
            let h = r0.height();
            let (cx, gx) = accrocher(&[min.x, min.x + l / 2.0, min.x + l], &xs, seuil, pas);
            let (cy, gy) = accrocher(&[min.y, min.y + h / 2.0, min.y + h], &ys, seuil, pas);
            guides.extend(gx.map(|x| (true, x)));
            guides.extend(gy.map(|y| (false, y)));
            let d = egui::vec2((delta.x + cx).round(), (delta.y + cy).round());
            if let Some(m) = &mut e.remplir {
                m[0] += d.x;
                m[2] -= d.x;
                m[1] += d.y;
                m[3] -= d.y;
            } else {
                e.position[0] += d.x;
                e.position[1] += d.y;
            }
        } else {
            let mut r = r0;
            let mut bord = |v: f32, axe_x: bool| -> f32 {
                let (corr, ligne) = accrocher(&[v], if axe_x { &xs } else { &ys }, seuil, pas);
                if let Some(l) = ligne {
                    guides.push((axe_x, l));
                }
                (v + corr).round()
            };
            if g.bords & GAUCHE != 0 {
                r.min.x = bord(r0.min.x + delta.x, true).min(r0.max.x - 1.0);
            }
            if g.bords & DROITE != 0 {
                r.max.x = bord(r0.max.x + delta.x, true).max(r0.min.x + 1.0);
            }
            if g.bords & HAUT != 0 {
                r.min.y = bord(r0.min.y + delta.y, false).min(r0.max.y - 1.0);
            }
            if g.bords & BAS != 0 {
                r.max.y = bord(r0.max.y + delta.y, false).max(r0.min.y + 1.0);
            }
            let (dl, dt) = (r.min.x - r0.min.x, r.min.y - r0.min.y);
            let (dw, dh) = (r.width() - r0.width(), r.height() - r0.height());
            if let Some(m) = &mut e.remplir {
                m[0] += dl;
                m[2] -= dl + dw;
                m[1] += dt;
                m[3] -= dt + dh;
            } else {
                e.taille = [(e.taille[0] + dw).max(0.0), (e.taille[1] + dh).max(0.0)];
                if !dans_flux {
                    // Au centième : le fichier reste lisible, l'écart (< 0,01 px) est invisible.
                    e.position[0] = ((e.position[0] + dl + e.ancre[0] * dw) * 100.0).round() / 100.0;
                    e.position[1] = ((e.position[1] + dt + e.ancre[1] * dh) * 100.0).round() / 100.0;
                }
            }
        }
        let id = g.id;
        ed.ui.guides = guides;
        if let Some(cible) = ed.doc.interface.element_mut(id)
            && *cible != e
        {
            *cible = e;
            ed.doc.toucher();
        }
    }

    // Dessins par-dessus l'image : contours, survol, sélection, ancre, guides.
    if ed.ui.contours {
        for (id, r) in &c.rects {
            if c.visibles.contains(id) {
                peintre.rect_stroke(
                    rect_ecran(*r),
                    0.0,
                    egui::Stroke::new(1.0, egui::Color32::from_white_alpha(28)),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
    if let Some(id) = survole
        && Some(id) != ed.doc.selection
        && let Some(r) = c.rects.get(&id)
    {
        peintre.rect_stroke(
            rect_ecran(*r),
            0.0,
            egui::Stroke::new(1.0, SURVOL),
            egui::StrokeKind::Outside,
        );
    }
    if let Some((id, r)) = selection {
        let re = rect_ecran(r);
        peintre.rect_stroke(re, 0.0, egui::Stroke::new(2.0, ACCENT), egui::StrokeKind::Outside);
        for (_, q) in poignees(re) {
            let carre = egui::Rect::from_center_size(q, egui::vec2(8.0, 8.0));
            peintre.rect_filled(carre, 1.0, egui::Color32::WHITE);
            peintre.rect_stroke(
                carre,
                1.0,
                egui::Stroke::new(1.0, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        if let Some(e) = ed.doc.interface.element(id) {
            if e.remplir.is_none() && !place_par_parent(&ed.doc.interface, e) {
                // Ancre : point du parent où l'élément est accroché, relié au même point de l'élément.
                let p = rect_parent(&ed.doc.interface, c, e);
                let a = vers_ecran(egui::pos2(
                    p.min.x + e.ancre[0] * p.width(),
                    p.min.y + e.ancre[1] * p.height(),
                ));
                let b = egui::pos2(
                    re.min.x + e.ancre[0] * re.width(),
                    re.min.y + e.ancre[1] * re.height(),
                );
                peintre.line_segment([a, b], egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.7)));
                let losange = vec![
                    a + egui::vec2(0.0, -6.0),
                    a + egui::vec2(6.0, 0.0),
                    a + egui::vec2(0.0, 6.0),
                    a + egui::vec2(-6.0, 0.0),
                ];
                peintre.add(egui::Shape::convex_polygon(
                    losange,
                    ACCENT,
                    egui::Stroke::new(1.0, egui::Color32::WHITE),
                ));
            }
            let etiquette = format!("{} · {:.0} × {:.0}", e.nom, r.width(), r.height());
            let pos = egui::pos2(re.min.x, re.min.y - 4.0);
            let galerie =
                peintre.layout_no_wrap(etiquette, egui::FontId::proportional(12.0), egui::Color32::WHITE);
            let fond = egui::Rect::from_min_size(
                pos - egui::vec2(0.0, galerie.size().y + 2.0),
                galerie.size() + egui::vec2(8.0, 2.0),
            );
            peintre.rect_filled(fond, 3.0, ACCENT);
            peintre.galley(
                fond.min + egui::vec2(4.0, 1.0),
                galerie,
                theme::couleur::SUR_ACCENT,
            );
        }
    }
    // Guides d'accroche : à l'accent, sur toute la surface utile (on voit à quoi l'élément s'aligne).
    for &(vertical, v) in &ed.ui.guides {
        let trait_ = egui::Stroke::new(1.0, ACCENT);
        if vertical {
            let x = vers_ecran(egui::pos2(v, 0.0)).x;
            peintre.line_segment([egui::pos2(x, utile.min.y), egui::pos2(x, utile.max.y)], trait_);
        } else {
            let y = vers_ecran(egui::pos2(0.0, v)).y;
            peintre.line_segment([egui::pos2(utile.min.x, y), egui::pos2(utile.max.x, y)], trait_);
        }
    }
    if let Some(p) = pointeur.filter(|p| utile.contains(*p)) {
        let q = vers_canevas(p);
        peintre.text(
            utile.left_bottom() + egui::vec2(10.0, -10.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{:.0}, {:.0}", q.x, q.y),
            egui::FontId::monospace(12.0),
            theme::couleur::TEXTE_FAIBLE,
        );
    }
    regles(&peintre, zone, origine, zoom, selection.map(|(_, r)| r), pointeur);
    commandes_canevas(ui, ed, utile);
    reponse.hovered()
}

/// Fond du canevas : le plus sombre de l'éditeur, avec un point discret tous les [`PAS_MOTIF`] px. Le motif suit le
/// défilement (calé sur `origine`) : il donne la sensation de déplacer une table, pas une image.
fn fond_canevas(peintre: &egui::Painter, utile: egui::Rect, origine: egui::Pos2) {
    peintre.rect_filled(utile, 0.0, theme::couleur::FOND_APP);
    let point = egui::Color32::from_white_alpha(12);
    let x0 = utile.min.x + (origine.x - utile.min.x).rem_euclid(PAS_MOTIF);
    let y0 = utile.min.y + (origine.y - utile.min.y).rem_euclid(PAS_MOTIF);
    let mut y = y0;
    while y < utile.max.y {
        let mut x = x0;
        while x < utile.max.x {
            peintre.rect_filled(
                egui::Rect::from_center_size(egui::pos2(x, y), egui::vec2(1.5, 1.5)),
                0.0,
                point,
            );
            x += PAS_MOTIF;
        }
        y += PAS_MOTIF;
    }
}

/// Pas des graduations des règles (px de la référence) : le plus petit de la suite 1-2-5 dont deux libellés sont
/// écartés d'au moins 64 px à l'écran. Rend (pas majeur, nombre de divisions mineures).
fn pas_regle(zoom: f32) -> (f32, u32) {
    const SUITE: [(f32, u32); 13] = [
        (1.0, 5),
        (2.0, 4),
        (5.0, 5),
        (10.0, 5),
        (20.0, 4),
        (50.0, 5),
        (100.0, 5),
        (200.0, 4),
        (500.0, 5),
        (1000.0, 5),
        (2000.0, 4),
        (5000.0, 5),
        (10_000.0, 5),
    ];
    SUITE
        .into_iter()
        .find(|(pas, _)| pas * zoom >= 64.0)
        .unwrap_or(SUITE[SUITE.len() - 1])
}

/// Règles du haut et de gauche : graduations en px de la référence, plage de la sélection à l'accent sourd, position
/// du pointeur à l'accent. `selection` est en px de la référence, `pointeur` en px d'écran.
fn regles(
    peintre: &egui::Painter,
    zone: egui::Rect,
    origine: egui::Pos2,
    zoom: f32,
    selection: Option<egui::Rect>,
    pointeur: Option<egui::Pos2>,
) {
    let e = EPAISSEUR_REGLE;
    let haut = egui::Rect::from_min_max(
        egui::pos2(zone.min.x + e, zone.min.y),
        egui::pos2(zone.max.x, zone.min.y + e),
    );
    let gauche = egui::Rect::from_min_max(
        egui::pos2(zone.min.x, zone.min.y + e),
        egui::pos2(zone.min.x + e, zone.max.y),
    );
    let coin = egui::Rect::from_min_size(zone.min, egui::vec2(e, e));
    let (fond, bord, texte) = (
        theme::couleur::PANNEAU,
        theme::couleur::BORD,
        theme::couleur::TEXTE_FAIBLE,
    );
    let police = egui::FontId::monospace(9.5);
    let (pas, divisions) = pas_regle(zoom);
    let mineur = pas / divisions as f32;

    for horizontale in [true, false] {
        let bande = if horizontale { haut } else { gauche };
        let p = peintre.with_clip_rect(bande.intersect(peintre.clip_rect()));
        p.rect_filled(bande, 0.0, fond);
        // Coordonnée d'écran le long de la règle d'une valeur de la référence, et l'inverse.
        let (o, debut, fin) = if horizontale {
            (origine.x, bande.min.x, bande.max.x)
        } else {
            (origine.y, bande.min.y, bande.max.y)
        };
        let vers = |v: f32| o + v * zoom;
        if let Some(s) = selection {
            let (a, b) = if horizontale {
                (s.min.x, s.max.x)
            } else {
                (s.min.y, s.max.y)
            };
            let r = if horizontale {
                egui::Rect::from_x_y_ranges(vers(a)..=vers(b), bande.y_range())
            } else {
                egui::Rect::from_x_y_ranges(bande.x_range(), vers(a)..=vers(b))
            };
            p.rect_filled(r, 0.0, theme::couleur::ACCENT_FOND);
        }
        // Indices entiers (pas de dérive de flottants) ; borné par la largeur : ≥ 12 px entre deux traits.
        let k0 = ((debut - o) / zoom / mineur).floor() as i64;
        let k1 = ((fin - o) / zoom / mineur).ceil() as i64;
        for k in k0..=k1 {
            let v = k as f32 * mineur;
            let s = vers(v);
            let majeur = k.rem_euclid(i64::from(divisions)) == 0;
            let longueur = if majeur { e * 0.55 } else { e * 0.2 };
            if horizontale {
                p.line_segment(
                    [egui::pos2(s, bande.max.y - longueur), egui::pos2(s, bande.max.y)],
                    egui::Stroke::new(1.0, bord_fort_ou(majeur)),
                );
                if majeur {
                    p.text(
                        egui::pos2(s + 3.0, bande.min.y + 1.0),
                        egui::Align2::LEFT_TOP,
                        format!("{v:.0}"),
                        police.clone(),
                        texte,
                    );
                }
            } else {
                p.line_segment(
                    [egui::pos2(bande.max.x - longueur, s), egui::pos2(bande.max.x, s)],
                    egui::Stroke::new(1.0, bord_fort_ou(majeur)),
                );
                if majeur {
                    // Libellé tourné d'un quart de tour : il se lit de bas en haut, au-dessus du trait.
                    let galee = p.layout_no_wrap(format!("{v:.0}"), police.clone(), texte);
                    p.add(
                        egui::epaint::TextShape::new(egui::pos2(bande.min.x + 1.0, s - 3.0), galee, texte)
                            .with_angle(-std::f32::consts::FRAC_PI_2),
                    );
                }
            }
        }
        if let Some(q) = pointeur {
            if horizontale && (debut..=fin).contains(&q.x) {
                p.line_segment(
                    [egui::pos2(q.x, bande.min.y), egui::pos2(q.x, bande.max.y)],
                    egui::Stroke::new(1.0, ACCENT),
                );
            } else if !horizontale && (debut..=fin).contains(&q.y) {
                p.line_segment(
                    [egui::pos2(bande.min.x, q.y), egui::pos2(bande.max.x, q.y)],
                    egui::Stroke::new(1.0, ACCENT),
                );
            }
        }
        // Trait qui sépare la règle du canevas.
        let bord_interieur = if horizontale {
            [bande.left_bottom(), bande.right_bottom()]
        } else {
            [bande.right_top(), bande.right_bottom()]
        };
        p.line_segment(bord_interieur, egui::Stroke::new(1.0, bord));
    }
    peintre.rect_filled(coin, 0.0, fond);
    peintre.line_segment(
        [coin.right_top(), coin.right_bottom()],
        egui::Stroke::new(1.0, bord),
    );
    peintre.line_segment(
        [coin.left_bottom(), coin.right_bottom()],
        egui::Stroke::new(1.0, bord),
    );
}

/// Couleur d'un trait de règle : plus marqué pour une graduation majeure.
fn bord_fort_ou(majeur: bool) -> egui::Color32 {
    if majeur {
        theme::couleur::TEXTE_FAIBLE
    } else {
        theme::couleur::BORD_FORT
    }
}

/// Change le zoom d'un facteur en gardant le centre de la vue en place.
fn zoomer(ed: &mut Editeur, facteur: f32) {
    let avant = ed.ui.zoom;
    let apres = (avant * facteur).clamp(ZOOM_MIN, ZOOM_MAX);
    // Le point au centre de la vue vaut taille / 2 − décalage / zoom : il reste fixe si le décalage suit le zoom.
    ed.ui.decalage *= apres / avant;
    ed.ui.zoom = apres;
}

/// Commandes compactes en bas à droite du canevas : grille et son pas, magnétisme, contours, zoom, aide des gestes.
fn commandes_canevas(ui: &mut egui::Ui, ed: &mut Editeur, utile: egui::Rect) {
    let marge = theme::espace::S;
    let hauteur = 36.0;
    let cadre = egui::Rect::from_min_max(
        egui::pos2(utile.min.x + marge, utile.max.y - marge - hauteur),
        utile.max - egui::vec2(marge, marge),
    );
    let mut barre = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(cadre)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    // Le fond de la boîte prend les clics avant le canevas (largeur de l'image précédente : les boutons, ajoutés
    // après, restent au-dessus de lui).
    let largeur = ed.ui.largeur_commandes.min(cadre.width());
    if largeur > 0.0 {
        let fond_boite = egui::Rect::from_x_y_ranges((cadre.max.x - largeur)..=cadre.max.x, cadre.y_range());
        barre.interact(
            fond_boite,
            barre.id().with("fond_commandes"),
            egui::Sense::click_and_drag(),
        );
    }
    // Le fond se dessine sous les boutons, une fois leur largeur connue.
    let fond = barre.painter().add(egui::Shape::Noop);
    barre.spacing_mut().item_spacing.x = 2.0;
    barre.add_space(6.0);
    theme::bulle_aide(&mut barre, AIDE_GESTES);
    theme::separateur_vertical(&mut barre);
    if theme::bouton_outil(&mut barre, "", "100 %", false)
        .on_hover_text("Zoom à 100 %")
        .clicked()
    {
        ed.ui.zoom = 1.0;
        ed.ui.decalage = egui::Vec2::ZERO;
    }
    if theme::bouton_outil(&mut barre, icones::AJUSTER, "", false)
        .on_hover_text("Ajuster : voir tout l'écran de référence")
        .clicked()
    {
        ed.ui.ajuster = true;
    }
    if theme::bouton_outil(&mut barre, icones::AJOUTER, "", false)
        .on_hover_text("Zoom avant")
        .clicked()
    {
        zoomer(ed, 1.25);
    }
    barre.add_sized(
        [46.0, 20.0],
        egui::Label::new(
            egui::RichText::new(format!("{:.0} %", ed.ui.zoom * 100.0))
                .monospace()
                .size(12.0)
                .color(theme::couleur::TEXTE_DOUX),
        ),
    );
    if theme::bouton_outil(&mut barre, icones::RETIRER, "", false)
        .on_hover_text("Zoom arrière")
        .clicked()
    {
        zoomer(ed, 0.8);
    }
    theme::separateur_vertical(&mut barre);
    if theme::bouton_outil(&mut barre, icones::ZONE, "", ed.ui.contours)
        .on_hover_text("Contours : montrer le contour de chaque élément")
        .clicked()
    {
        ed.ui.contours = !ed.ui.contours;
    }
    if theme::bouton_outil(&mut barre, icones::AIMANT, "", ed.ui.magnetisme)
        .on_hover_text(
            "Magnétisme : accroche aux bords et au centre du parent et des voisins, sinon à la grille (Alt : libre)",
        )
        .clicked()
    {
        ed.ui.magnetisme = !ed.ui.magnetisme;
    }
    let grille = ed.ui.grille;
    barre
        .add_enabled(
            grille,
            egui::DragValue::new(&mut ed.ui.pas_grille)
                .range(2.0..=128.0)
                .speed(0.5)
                .suffix(" px"),
        )
        .on_hover_text("Pas de la grille");
    if theme::bouton_outil(&mut barre, icones::GRILLE, "", grille)
        .on_hover_text("Grille : afficher la grille du canevas")
        .clicked()
    {
        ed.ui.grille = !ed.ui.grille;
    }
    barre.add_space(4.0);
    let boite = egui::Rect::from_x_y_ranges(barre.min_rect().x_range(), cadre.y_range());
    ed.ui.largeur_commandes = boite.width();
    barre.painter().set(
        fond,
        egui::Shape::Vec(vec![
            egui::Shadow {
                offset: [0, 4],
                blur: 14,
                spread: 0,
                color: egui::Color32::from_black_alpha(110),
            }
            .as_shape(boite, 8)
            .into(),
            egui::epaint::RectShape::new(
                boite,
                8,
                theme::couleur::PANNEAU,
                egui::Stroke::new(1.0, theme::couleur::BORD_FORT),
                egui::StrokeKind::Inside,
            )
            .into(),
        ]),
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Inspecteur
// ---------------------------------------------------------------------------------------------------------------

fn vers_u8(c: &Couleur) -> [u8; 4] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Sépare l'unité « (px) » d'un libellé : elle passe en suffixe du champ, le libellé reste court.
fn unite_px(libelle: &str) -> (&str, &str) {
    libelle
        .strip_suffix(" (px)")
        .map_or((libelle, ""), |l| (l, " px"))
}

/// Couleur (sRGB + alpha) sur une ligne de réglage, avec sa valeur en clair. Rend vrai si elle a changé.
fn couleur(ui: &mut egui::Ui, libelle: &str, c: &mut Couleur) -> bool {
    theme::reglage(ui, libelle, |ui| {
        // Teinte / saturation / valeur : l'alpha reste indépendant des composantes (pas de prémultiplication).
        let mut hsva = egui::ecolor::Hsva::from_srgba_unmultiplied(vers_u8(c));
        let r =
            egui::color_picker::color_edit_button_hsva(ui, &mut hsva, egui::color_picker::Alpha::OnlyBlend);
        if r.changed() {
            *c = hsva.to_srgba_unmultiplied().map(|v| v as f32 / 255.0);
        }
        let [rouge, vert, bleu, alpha] = vers_u8(c);
        ui.label(
            egui::RichText::new(format!(
                "#{rouge:02X}{vert:02X}{bleu:02X}  {:.0} %",
                f32::from(alpha) / 2.55
            ))
            .monospace()
            .size(11.5)
            .color(theme::couleur::TEXTE_FAIBLE),
        );
        r.changed()
    })
}

/// Valeur numérique bornée sur une ligne de réglage. Rend vrai si elle a changé.
fn nombre(ui: &mut egui::Ui, libelle: &str, v: &mut f32, min: f32, max: f32, vitesse: f64) -> bool {
    let (libelle, suffixe) = unite_px(libelle);
    theme::reglage(ui, libelle, |ui| {
        ui.add(
            egui::DragValue::new(v)
                .range(min..=max)
                .speed(vitesse)
                .suffix(suffixe),
        )
        .changed()
    })
}

/// Deux valeurs côte à côte (X / Y, L / H) sur une ligne de réglage. Rend vrai si l'une a changé.
fn deux(ui: &mut egui::Ui, libelle: &str, v: &mut [f32; 2], min: f32, max: f32, noms: [&str; 2]) -> bool {
    theme::reglage(ui, libelle, |ui| {
        let ecart = ui.spacing().item_spacing.x;
        let largeur = ((ui.available_width() - ecart) / 2.0).max(48.0);
        let hauteur = ui.spacing().interact_size.y;
        let mut change = false;
        for (k, n) in noms.iter().enumerate() {
            change |= ui
                .add_sized(
                    [largeur, hauteur],
                    egui::DragValue::new(&mut v[k])
                        .range(min..=max)
                        .speed(1.0)
                        .prefix(format!("{n}  ")),
                )
                .changed();
        }
        change
    })
}

/// Liste déroulante sur une ligne de réglage. Rend vrai si la valeur a changé.
fn combo<T: PartialEq + Copy>(ui: &mut egui::Ui, libelle: &str, v: &mut T, choix: &[(T, &str)]) -> bool {
    theme::reglage(ui, libelle, |ui| {
        let courant = choix.iter().find(|(c, _)| c == v).map_or("?", |(_, n)| *n);
        let mut change = false;
        egui::ComboBox::from_id_salt(libelle)
            .width(ui.available_width())
            .selected_text(courant)
            .show_ui(ui, |ui| {
                for (c, n) in choix {
                    change |= ui.selectable_value(v, *c, *n).changed();
                }
            });
        change
    })
}

/// Champ de texte d'une ligne sur une ligne de réglage.
fn ligne_texte(ui: &mut egui::Ui, libelle: &str, s: &mut String, indice: &str) -> egui::Response {
    theme::reglage(ui, libelle, |ui| {
        ui.add(
            egui::TextEdit::singleline(s)
                .hint_text(indice)
                .desired_width(f32::INFINITY),
        )
    })
}

/// Case à cocher alignée sur la colonne des contrôles.
fn case(ui: &mut egui::Ui, v: &mut bool, texte: &str) -> egui::Response {
    theme::reglage(ui, "", |ui| ui.checkbox(v, texte))
}

/// Grille 3 × 3 des ancres : un clic choisit le point du parent où l'élément est accroché. Rend l'ancre cliquée.
fn grille_ancre(ui: &mut egui::Ui, ancre: [f32; 2]) -> Option<[f32; 2]> {
    const VALEURS: [f32; 3] = [0.0, 0.5, 1.0];
    const NOMS_Y: [&str; 3] = ["En haut", "Au milieu", "En bas"];
    const NOMS_X: [&str; 3] = ["à gauche", "au centre", "à droite"];
    let (case, ecart) = (egui::vec2(22.0, 16.0), 2.0);
    let taille = case * 3.0 + egui::vec2(ecart * 4.0, ecart * 4.0);
    let (cadre, _) = ui.allocate_exact_size(taille, egui::Sense::hover());
    ui.painter().rect_filled(cadre, 4, theme::couleur::CHAMP);
    ui.painter().rect_stroke(
        cadre,
        4,
        egui::Stroke::new(1.0, theme::couleur::BORD),
        egui::StrokeKind::Inside,
    );
    let mut clique = None;
    for (j, ay) in VALEURS.into_iter().enumerate() {
        for (i, ax) in VALEURS.into_iter().enumerate() {
            let min = cadre.min
                + egui::vec2(
                    ecart + i as f32 * (case.x + ecart),
                    ecart + j as f32 * (case.y + ecart),
                );
            let r = egui::Rect::from_min_size(min, case);
            let rep = ui.interact(r, ui.id().with(("ancre", i, j)), egui::Sense::click());
            let choisi = ancre == [ax, ay];
            let (fond, point, rayon) = if choisi {
                (theme::couleur::ACCENT_FOND, ACCENT, 3.5)
            } else if rep.hovered() {
                (theme::couleur::SURFACE_HAUTE, theme::couleur::TEXTE, 2.5)
            } else {
                (egui::Color32::TRANSPARENT, theme::couleur::TEXTE_FAIBLE, 2.0)
            };
            ui.painter().rect_filled(r, 3, fond);
            ui.painter().circle_filled(r.center(), rayon, point);
            let nom = if i == 1 && j == 1 {
                "Au centre".to_owned()
            } else {
                format!("{} {}", NOMS_Y[j], NOMS_X[i])
            };
            if rep
                .on_hover_text(format!("{nom} du parent (l'élément garde sa place à l'écran)"))
                .clicked()
            {
                clique = Some([ax, ay]);
            }
        }
    }
    clique
}

fn inspecteur(ui: &mut egui::Ui, ed: &mut Editeur, canevas: Option<&Canevas>) {
    let Some(id) = ed
        .doc
        .selection
        .filter(|id| ed.doc.interface.element(*id).is_some())
    else {
        inspecteur_interface(ui, ed);
        return;
    };
    let rect = canevas.and_then(|c| c.rects.get(&id).copied());
    let parent_rect = canevas.and_then(|c| {
        let e = ed.doc.interface.element(id)?;
        Some(rect_parent(&ed.doc.interface, c, e))
    });
    let images = ed.doc.images.clone();
    let projet = ed.doc.projet.clone();
    let interface_ref = ed.doc.interface.clone();
    let Some(e) = ed.doc.interface.element_mut(id) else {
        return;
    };
    let avant = e.clone();
    let dans_flux = place_par_parent(&interface_ref, &avant);
    let mut message: Option<Result<String, String>> = None;
    let mut relister = false;

    // En-tête : genre de l'élément.
    theme::titre_panneau(ui, &format!("{}  {}", icone(e), e.contenu.genre()), |_| {});

    theme::titre_section(ui, "Élément", None);
    ligne_texte(ui, "Nom", &mut e.nom, "")
        .on_hover_text("Le jeu retrouve l'élément par ce nom (texte du score, barre de vie…)");
    nettoyer(&mut e.nom, MAX_NOM, false);
    if e.nom.trim().is_empty() {
        theme::message(ui, theme::Sens::Erreur, "Nom obligatoire.");
    } else if interface_ref
        .elements
        .iter()
        .any(|x| x.id != e.id && x.nom == e.nom)
    {
        theme::message(
            ui,
            theme::Sens::Attention,
            "Un autre élément porte ce nom : le jeu ne trouvera que le premier.",
        );
    }
    case(ui, &mut e.visible, "Visible");

    if dans_flux {
        theme::titre_section(
            ui,
            "Taille",
            Some(
                "Placé par son panneau (colonne ou ligne) : seule la taille compte. L'ordre se change dans la hiérarchie.",
            ),
        );
        deux(ui, "Taille", &mut e.taille, 0.0, 100_000.0, ["L", "H"]);
    } else if let Some(m) = &mut e.remplir {
        theme::titre_section(
            ui,
            "Position et taille",
            Some("L'élément remplit son parent, moins ces marges (négatives : il déborde)."),
        );
        let mut g = [m[0], m[1]];
        let mut d = [m[2], m[3]];
        deux(ui, "Marges G / H", &mut g, -100_000.0, 100_000.0, ["G", "H"]);
        deux(ui, "Marges D / B", &mut d, -100_000.0, 100_000.0, ["D", "B"]);
        *m = [g[0], g[1], d[0], d[1]];
        let fixer = theme::reglage(ui, "", |ui| {
            ui.button("Taille fixe")
                .on_hover_text("Ne plus remplir le parent : garde la place et la taille actuelles")
                .clicked()
        });
        if fixer {
            if let (Some(r), Some(p)) = (rect, parent_rect) {
                e.taille = [r.width(), r.height()];
                e.ancre = [0.0, 0.0];
                e.position = [r.min.x - p.min.x, r.min.y - p.min.y];
            }
            e.remplir = None;
        }
    } else {
        theme::titre_section(
            ui,
            "Position et taille",
            Some(
                "Ancre : point du parent où l'élément est accroché (garde sa place quand l'écran change de \
                 largeur). Décalage : écart entre ce point et le même point de l'élément.",
            ),
        );
        let (clique, ancre, change_fin) = theme::reglage(ui, "Ancre", |ui| {
            let clique = grille_ancre(ui, e.ancre);
            let mut ancre = e.ancre;
            let mut change = false;
            ui.vertical(|ui| {
                for (k, n) in ["x", "y"].iter().enumerate() {
                    change |= ui
                        .add(
                            egui::DragValue::new(&mut ancre[k])
                                .range(0.0..=1.0)
                                .speed(0.01)
                                .prefix(format!("{n}  ")),
                        )
                        .on_hover_text("Ancre fine (0 à 1)")
                        .changed();
                }
            });
            (clique, ancre, change)
        });
        if let Some(a) = clique {
            changer_ancre(e, a, rect, parent_rect);
        } else if change_fin {
            changer_ancre(e, ancre, rect, parent_rect);
        }
        deux(ui, "Décalage", &mut e.position, -100_000.0, 100_000.0, ["X", "Y"]);
        deux(ui, "Taille", &mut e.taille, 0.0, 100_000.0, ["L", "H"]);
        let remplir = theme::reglage(ui, "", |ui| {
            ui.button("Remplir le parent")
                .on_hover_text("L'élément suit la taille de son parent (fond, cadre)")
                .clicked()
        });
        if remplir {
            e.remplir = Some([0.0; 4]);
        }
    }

    match &mut e.contenu {
        Contenu::Panneau(p) => {
            theme::titre_section(ui, "Disposition", None);
            combo(
                ui,
                "Enfants",
                &mut p.disposition,
                &[
                    (Disposition::Libre, "Libres (chacun son ancre)"),
                    (Disposition::Colonne, "En colonne"),
                    (Disposition::Ligne, "En ligne"),
                ],
            );
            case(ui, &mut p.defilement, "Défilement (liste)")
                .on_hover_text("Le contenu qui dépasse défile à la molette, avec une barre de défilement");
            if p.disposition != Disposition::Libre {
                nombre(ui, "Écart (px)", &mut p.ecart, 0.0, 10_000.0, 0.5);
                nombre(ui, "Marge interne (px)", &mut p.marge_interne, 0.0, 10_000.0, 0.5);
                combo(
                    ui,
                    "Alignement",
                    &mut p.alignement,
                    &[
                        (Alignement::Debut, "Début"),
                        (Alignement::Centre, "Centre"),
                        (Alignement::Fin, "Fin"),
                    ],
                );
            }
            theme::titre_section(ui, "Apparence", None);
            couleur(ui, "Fond", &mut p.fond);
            nombre(ui, "Bordure (px)", &mut p.bordure, 0.0, 256.0, 0.2);
            couleur(ui, "Couleur bordure", &mut p.couleur_bordure);
            nombre(ui, "Arrondi (px)", &mut p.arrondi, 0.0, 1000.0, 0.5);
        }
        Contenu::Texte(t) => {
            theme::titre_section(ui, "Texte", None);
            ui.add(
                egui::TextEdit::multiline(&mut t.texte)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            nettoyer(&mut t.texte, MAX_TEXTE, true);
            theme::titre_section(ui, "Apparence", None);
            nombre(ui, "Taille du texte (px)", &mut t.taille, POLICE.0, POLICE.1, 0.3);
            couleur(ui, "Couleur", &mut t.couleur);
            case(ui, &mut t.gras, "Gras");
            combo(
                ui,
                "Alignement",
                &mut t.alignement,
                &[
                    (AlignementTexte::Gauche, "Gauche"),
                    (AlignementTexte::Centre, "Centre"),
                    (AlignementTexte::Droite, "Droite"),
                ],
            );
            combo(
                ui,
                "Vertical",
                &mut t.vertical,
                &[
                    (Vertical::Haut, "Haut"),
                    (Vertical::Centre, "Milieu"),
                    (Vertical::Bas, "Bas"),
                ],
            );
        }
        Contenu::Bouton(b) => {
            theme::titre_section(ui, "Bouton", None);
            ligne_texte(ui, "Texte", &mut b.texte, "");
            nettoyer(&mut b.texte, MAX_TEXTE, false);
            champ_action(
                ui,
                &mut b.action,
                "menu.jouer",
                "Nom envoyé au jeu au clic (message ActionUi). Le jeu l'associe à son code ; un nom inconnu ne \
                 fait rien.",
            );
            theme::titre_section(ui, "Apparence", None);
            nombre(
                ui,
                "Taille du texte (px)",
                &mut b.taille_texte,
                POLICE.0,
                POLICE.1,
                0.3,
            );
            couleur(ui, "Couleur texte", &mut b.couleur_texte);
            couleur(ui, "Fond", &mut b.fond);
            couleur(ui, "Fond au survol", &mut b.fond_survol);
            couleur(ui, "Fond à l'appui", &mut b.fond_appui);
            nombre(ui, "Bordure (px)", &mut b.bordure, 0.0, 256.0, 0.2);
            couleur(ui, "Couleur bordure", &mut b.couleur_bordure);
            nombre(ui, "Arrondi (px)", &mut b.arrondi, 0.0, 1000.0, 0.5);
        }
        Contenu::Image(im) => {
            theme::titre_section(ui, "Image", None);
            theme::reglage(ui, "Fichier", |ui| {
                let courant = if im.image.is_empty() {
                    "(aucune)".to_string()
                } else {
                    im.image.clone()
                };
                egui::ComboBox::from_id_salt("image")
                    .width(ui.available_width())
                    .selected_text(courant)
                    .show_ui(ui, |ui| {
                        for n in &images {
                            ui.selectable_value(&mut im.image, n.clone(), n);
                        }
                    });
            });
            if !im.image.is_empty() && !images.contains(&im.image) {
                theme::message(
                    ui,
                    theme::Sens::Erreur,
                    "Image absente du projet : affichée en magenta.",
                );
            }
            let importer = theme::reglage(ui, "", |ui| {
                ui.button(format!("{}  Importer un PNG…", icones::DOSSIER_OUVERT))
                    .on_hover_text(
                        "Copié dans interfaces/images/ du projet (PNG, 4096 px de côté et 8 Mio au plus)",
                    )
                    .clicked()
            });
            if importer
                && let Some(p) = &projet
                && let Some(source) = rfd::FileDialog::new()
                    .add_filter("Image PNG", &["png"])
                    .pick_file()
            {
                let nom = nom_image_propose(
                    &source
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
                match p.importer_image(&source, &nom) {
                    Ok(()) => {
                        im.image = nom.clone();
                        relister = true;
                        message = Some(Ok(format!("Image « {nom} » importée.")));
                    }
                    Err(err) => message = Some(Err(format!("Import refusé : {err}"))),
                }
            }
            theme::titre_section(ui, "Apparence", None);
            couleur(ui, "Teinte", &mut im.teinte);
        }
        Contenu::Barre(b) => {
            theme::titre_section(
                ui,
                "Barre",
                Some("En jeu : modifier le composant ValeurBarre de cet élément."),
            );
            theme::curseur(ui, "Valeur", &mut b.valeur, 0.0..=1.0, "", false);
            combo(
                ui,
                "Remplissage",
                &mut b.sens,
                &[
                    (Sens::Droite, "Vers la droite"),
                    (Sens::Gauche, "Vers la gauche"),
                    (Sens::Haut, "Vers le haut"),
                    (Sens::Bas, "Vers le bas"),
                ],
            );
            theme::titre_section(ui, "Apparence", None);
            couleur(ui, "Partie remplie", &mut b.couleur);
            couleur(ui, "Fond", &mut b.fond);
            nombre(ui, "Arrondi (px)", &mut b.arrondi, 0.0, 1000.0, 0.5);
        }
        Contenu::Saisie(s) => {
            theme::titre_section(ui, "Champ de saisie", None);
            ligne_texte(ui, "Texte initial", &mut s.valeur, "");
            nettoyer(&mut s.valeur, s.max_caracteres as usize, false);
            ligne_texte(ui, "Indice", &mut s.indice, "")
                .on_hover_text("Texte grisé affiché quand le champ est vide");
            nettoyer(&mut s.indice, 200, false);
            champ_action(
                ui,
                &mut s.action,
                "options.pseudo",
                "Envoyée avec le texte quand le joueur appuie sur Entrée",
            );
            theme::reglage(ui, "Longueur max", |ui| {
                ui.add(
                    egui::DragValue::new(&mut s.max_caracteres)
                        .range(1..=1000)
                        .suffix(" car."),
                )
            });
            combo(
                ui,
                "Caractères",
                &mut s.filtre,
                &[
                    (Filtre::Tout, "Tous"),
                    (Filtre::Chiffres, "Chiffres"),
                    (Filtre::Alphanumerique, "Lettres et chiffres"),
                ],
            );
            theme::titre_section(
                ui,
                "Apparence",
                Some("Pas de masquage de mot de passe : Bevy 0.20 ne le permet pas encore."),
            );
            nombre(
                ui,
                "Taille du texte (px)",
                &mut s.taille_texte,
                POLICE.0,
                POLICE.1,
                0.3,
            );
            couleur(ui, "Couleur texte", &mut s.couleur_texte);
            couleur(ui, "Fond", &mut s.fond);
            couleur(ui, "Couleur bordure", &mut s.couleur_bordure);
            couleur(ui, "Bordure active", &mut s.couleur_focus);
            nombre(ui, "Bordure (px)", &mut s.bordure, 0.0, 256.0, 0.2);
            nombre(ui, "Arrondi (px)", &mut s.arrondi, 0.0, 1000.0, 0.5);
        }
        Contenu::Case(c) => {
            theme::titre_section(ui, "Case à cocher", None);
            ligne_texte(ui, "Libellé", &mut c.texte, "");
            nettoyer(&mut c.texte, MAX_TEXTE, false);
            case(ui, &mut c.cochee, "Cochée au départ");
            champ_action(
                ui,
                &mut c.action,
                "options.sous_titres",
                "Envoyée avec oui / non à chaque changement",
            );
            theme::titre_section(ui, "Apparence", None);
            nombre(
                ui,
                "Taille du texte (px)",
                &mut c.taille_texte,
                POLICE.0,
                POLICE.1,
                0.3,
            );
            couleur(ui, "Couleur libellé", &mut c.couleur_texte);
            couleur(ui, "Case cochée", &mut c.couleur);
        }
        Contenu::Curseur(c) => {
            theme::titre_section(ui, "Curseur", None);
            theme::reglage(ui, "Plage", |ui| {
                ui.add(egui::DragValue::new(&mut c.min).speed(0.1).prefix("min  "));
                ui.add(egui::DragValue::new(&mut c.max).speed(0.1).prefix("max  "));
            });
            if c.max <= c.min {
                c.max = c.min + 1.0;
            }
            let (min, max) = (c.min, c.max);
            theme::curseur(ui, "Valeur initiale", &mut c.valeur, min..=max, "", false);
            c.valeur = c.valeur.clamp(min, max);
            nombre(ui, "Pas (0 : libre)", &mut c.pas, 0.0, max - min, 0.05);
            champ_action(
                ui,
                &mut c.action,
                "options.volume",
                "Envoyée avec la valeur à chaque changement",
            );
            theme::titre_section(ui, "Apparence", None);
            couleur(ui, "Rail", &mut c.fond);
            couleur(ui, "Partie remplie", &mut c.couleur);
            couleur(ui, "Poignée", &mut c.couleur_poignee);
        }
        Contenu::Choix(c) => {
            theme::titre_section(
                ui,
                "Liste de choix",
                Some("Le rond choisit l'option affichée au départ."),
            );
            liste_libelles(ui, "une option", &mut c.options, &mut c.choisi);
            champ_action(
                ui,
                &mut c.action,
                "options.qualite",
                "Envoyée avec l'option choisie",
            );
            theme::titre_section(ui, "Apparence", None);
            nombre(
                ui,
                "Taille du texte (px)",
                &mut c.taille_texte,
                POLICE.0,
                POLICE.1,
                0.3,
            );
            couleur(ui, "Couleur texte", &mut c.couleur_texte);
            couleur(ui, "Fond", &mut c.fond);
            couleur(ui, "Fond au survol", &mut c.fond_survol);
            couleur(ui, "Fond de la liste", &mut c.fond_liste);
            nombre(ui, "Arrondi (px)", &mut c.arrondi, 0.0, 1000.0, 0.5);
        }
        Contenu::Onglets(o) => {
            theme::titre_section(
                ui,
                "Onglets",
                Some(
                    "Chaque enfant est une page (1er enfant = 1er onglet). Ajoutez un panneau avec les onglets \
                     sélectionnés : il remplit la page. Le rond choisit l'onglet ouvert au départ.",
                ),
            );
            liste_libelles(ui, "un onglet", &mut o.onglets, &mut o.choisi);
            champ_action(ui, &mut o.action, "menu.onglet", "Envoyée avec l'onglet choisi");
            theme::titre_section(ui, "Apparence", None);
            nombre(ui, "Hauteur barre (px)", &mut o.hauteur_barre, 8.0, 1000.0, 0.5);
            nombre(
                ui,
                "Taille du texte (px)",
                &mut o.taille_texte,
                POLICE.0,
                POLICE.1,
                0.3,
            );
            couleur(ui, "Couleur titres", &mut o.couleur_texte);
            couleur(ui, "Fond de la barre", &mut o.fond);
            couleur(ui, "Onglet actif", &mut o.fond_actif);
            couleur(ui, "Fond de la page", &mut o.fond_page);
            nombre(ui, "Arrondi (px)", &mut o.arrondi, 0.0, 1000.0, 0.5);
        }
    }

    let change = *e != avant;
    ui.add_space(theme::espace::L);
    ui.separator();
    ui.horizontal(|ui| {
        if ui
            .button(format!("{}  Dupliquer", icones::AJOUTER))
            .on_hover_text("Ctrl+D")
            .clicked()
        {
            ed.doc.dupliquer_selection();
        }
        if ui
            .button(format!("{}  Copier", icones::COPIER))
            .on_hover_text("Ctrl+C")
            .clicked()
        {
            ed.doc.copier();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button(
                    egui::RichText::new(format!("{}  Supprimer", icones::SUPPRIMER))
                        .color(theme::couleur::ERREUR),
                )
                .on_hover_text("Suppr")
                .clicked()
            {
                ed.doc.supprimer_selection();
            }
        });
    });
    if change {
        ed.doc.toucher();
    }
    if relister {
        ed.doc.relister_images();
    }
    match message {
        Some(Ok(m)) => ed.doc.info(m),
        Some(Err(m)) => ed.doc.echec(m),
        None => {}
    }
}

/// Champ « action » filtré sur une ligne de réglage, avec message si invalide.
fn champ_action(ui: &mut egui::Ui, action: &mut String, indice: &str, aide: &str) {
    ligne_texte(ui, "Action", action, indice).on_hover_text(aide);
    filtrer_action(action);
    if !action_sure(action) {
        theme::message(
            ui,
            theme::Sens::Erreur,
            format!("Action : a-z, 0-9, _, - et . (ex. {indice})."),
        );
    }
}

/// Liste de libellés éditable (options, onglets) avec choix de celui affiché au départ. `un` : nom d'un libellé
/// avec son article (« une option »).
fn liste_libelles(ui: &mut egui::Ui, un: &str, libelles: &mut Vec<String>, choisi: &mut u32) {
    let mut retirer = None;
    let mut monter = None;
    let seul = libelles.len() <= 1;
    for (i, l) in libelles.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.radio_value(choisi, i as u32, "")
                .on_hover_text("Affiché au départ");
            let largeur = (ui.available_width() - 64.0).max(80.0);
            ui.add(egui::TextEdit::singleline(l).desired_width(largeur));
            if ui
                .add_enabled(i > 0, egui::Button::new(icones::FLECHE_HAUT).small())
                .on_hover_text("Monter")
                .clicked()
            {
                monter = Some(i);
            }
            if ui
                .add_enabled(!seul, egui::Button::new(icones::SUPPRIMER).small())
                .on_hover_text("Retirer")
                .clicked()
            {
                retirer = Some(i);
            }
        });
        nettoyer(l, MAX_NOM, false);
        if l.trim().is_empty() {
            theme::message(ui, theme::Sens::Erreur, "Libellé vide.");
        }
    }
    if let Some(i) = monter {
        libelles.swap(i - 1, i);
    }
    if let Some(i) = retirer
        && libelles.len() > 1
    {
        libelles.remove(i);
    }
    if libelles.len() < mcf_ui::format::MAX_OPTIONS
        && ui.button(format!("{}  Ajouter {un}", icones::AJOUTER)).clicked()
    {
        libelles.push(format!("Nouveau {}", libelles.len() + 1));
    }
    *choisi = (*choisi).min(libelles.len().saturating_sub(1) as u32);
}

/// Change l'ancre en gardant l'élément à la même place à l'écran (si sa place est connue).
fn changer_ancre(e: &mut Element, ancre: [f32; 2], rect: Option<egui::Rect>, parent: Option<egui::Rect>) {
    if let (Some(r), Some(p)) = (rect, parent) {
        // bord gauche dans le parent = ax · Lp + x − ax · l  ⇒  x = gauche − ax · Lp + ax · l
        let gauche = r.min.x - p.min.x;
        let haut = r.min.y - p.min.y;
        e.position = [
            (gauche - ancre[0] * p.width() + ancre[0] * e.taille[0]).round(),
            (haut - ancre[1] * p.height() + ancre[1] * e.taille[1]).round(),
        ];
    }
    e.ancre = ancre;
}

fn inspecteur_interface(ui: &mut egui::Ui, ed: &mut Editeur) {
    theme::titre_panneau(ui, "Interface", |_| {});
    if ed.doc.ouverte.is_none() {
        theme::etat_vide(
            ui,
            icones::INTERFACE,
            "Aucune interface ouverte",
            "Créez-en une ou ouvrez-en une dans la liste à gauche.",
        );
        return;
    }
    let avant = (ed.doc.interface.nom.clone(), ed.doc.interface.reference);
    theme::titre_section(ui, "Document", None);
    ligne_texte(ui, "Nom", &mut ed.doc.interface.nom, "");
    nettoyer(&mut ed.doc.interface.nom, MAX_NOM, false);
    let r = ed.doc.interface.reference;
    let libelle = RESOLUTIONS
        .iter()
        .find(|(v, _)| *v == r)
        .map_or_else(|| format!("{} × {}", r[0], r[1]), |(_, n)| n.to_string());
    theme::reglage(ui, "Résolution", |ui| {
        egui::ComboBox::from_id_salt("resolution")
            .width(ui.available_width())
            .selected_text(libelle)
            .show_ui(ui, |ui| {
                for (v, n) in RESOLUTIONS {
                    ui.selectable_value(&mut ed.doc.interface.reference, v, n);
                }
            })
            .response
            .on_hover_text("Résolution de référence : celle pour laquelle l'interface est dessinée")
    });
    theme::astuce(
        ui,
        "En jeu, l'interface suit la hauteur de la fenêtre ; les ancres absorbent les écarts de largeur.",
    );
    if (ed.doc.interface.nom.clone(), ed.doc.interface.reference) != avant {
        if ed.doc.interface.reference != avant.1 {
            ed.ui.ajuster = true;
        }
        ed.doc.toucher();
    }
    theme::titre_section(ui, "Contenu", None);
    let (elements, images) = (ed.doc.interface.elements.len(), ed.doc.images.len());
    theme::reglage(ui, "Éléments", |ui| ui.label(elements.to_string()));
    theme::reglage(ui, "Images du projet", |ui| ui.label(images.to_string()));
    theme::etat_vide(
        ui,
        icones::SELECTION,
        "Rien de sélectionné",
        "Cliquez un élément dans le canevas ou la hiérarchie pour le régler.",
    );
}

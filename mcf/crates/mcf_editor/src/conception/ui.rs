//! Panneaux egui : barre du haut (fichier, annuler, vues), étapes et outils à gauche, inspecteur à droite, barre
//! d'état en bas. L'espace restant est donné aux vues (`ZoneVues`).

use std::path::{Path, PathBuf};

use bevy::{prelude::*, window::FileDragAndDrop};
use bevy_egui::{EguiContexts, egui};
use mcf_carte::{
    Carte, Densite, Famille, GrapheRoutier, Manifeste, Origine, Transformation,
    export::{self, StylePlan},
    relief::Pinceau,
};
use mcf_geo::{ClasseRoute, polygone};

use super::{
    Disposition, Edition, Etape, Outil, Projet, Selection, ZoneVues,
    camera::{Orbite, VuePlan},
    fichiers::{Cible, Dialogue},
    modeles::Catalogue,
    outils,
};
use crate::theme;

fn pastille(ui: &mut egui::Ui, c: [u8; 3]) {
    theme::pastille(ui, egui::Color32::from_rgb(c[0], c[1], c[2]));
}

/// Aide d'un outil : une ligne discrète « ? Aide » dont la bulle donne le détail (plus de paragraphe permanent).
fn aide(ui: &mut egui::Ui, lignes: &[&str]) {
    ui.add_space(theme::espace::XS);
    ui.horizontal(|ui| {
        let texte = lignes.join("\n\n");
        theme::bulle_aide(ui, &texte);
        ui.label(
            egui::RichText::new("Aide")
                .small()
                .color(theme::couleur::TEXTE_FAIBLE),
        )
        .on_hover_text(texte);
    });
}

/// Largeur du rail des étapes (px).
const LARGEUR_RAIL: f32 = 72.0;

/// Élément du rail : icône au-dessus du nom, barre d'accent à gauche de l'étape active.
fn element_rail(ui: &mut egui::Ui, e: Etape, actif: bool) -> egui::Response {
    let (rect, rep) = ui.allocate_exact_size(egui::vec2(LARGEUR_RAIL, 58.0), egui::Sense::click());
    let rep = rep
        .on_hover_text(format!("{} — {} (touche {})", e.nom(), e.resume(), e.numero()))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let (fond, texte) = if actif {
            (theme::couleur::SURFACE, theme::couleur::ACCENT_CLAIR)
        } else if rep.hovered() {
            (theme::couleur::PANNEAU, theme::couleur::TEXTE)
        } else {
            (egui::Color32::TRANSPARENT, theme::couleur::TEXTE_FAIBLE)
        };
        let p = ui.painter();
        let carte = rect.shrink2(egui::vec2(6.0, 2.0));
        p.rect_filled(carte, 6, fond);
        if actif {
            let barre = egui::Rect::from_min_size(
                egui::pos2(rect.left(), carte.top() + 10.0),
                egui::vec2(3.0, carte.height() - 20.0),
            );
            p.rect_filled(barre, 2, theme::couleur::ACCENT);
        }
        p.text(
            carte.center_top() + egui::vec2(0.0, 19.0),
            egui::Align2::CENTER_CENTER,
            e.icone(),
            egui::FontId::proportional(19.0),
            if actif { theme::couleur::ACCENT } else { texte },
        );
        p.text(
            carte.center_bottom() - egui::vec2(0.0, 12.0),
            egui::Align2::CENTER_CENTER,
            e.nom(),
            theme::police_titre(11.0),
            texte,
        );
    }
    rep
}

/// Ce que la barre d'outils demande aux ressources qu'elle ne tient pas (pour ne pas les marquer modifiées à chaque
/// image).
#[derive(Default)]
struct ActionsBarre {
    affichage: bool,
    meteo: bool,
    recentrer: bool,
}

/// Barre d'outils de la carte : document, historique, vues, aimant, essais ; à droite météo, bibliothèque, aide.
fn barre_outils(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    edition: &mut Edition,
    affichage_ouvert: bool,
    calques_restreints: bool,
    meteo_ouvert: bool,
    meteo_actuel: mcf_meteo::PresetMeteo,
    etat_biblio: &mut super::bibliotheque::Etat,
) -> ActionsBarre {
    use crate::icones as ic;
    let mut actions = ActionsBarre::default();
    // Sous 1 600 px, les boutons perdent leur libellé (la bulle le donne toujours).
    let compact = ui.available_width() < 1600.0;
    let l = |t: &'static str| if compact { "" } else { t };
    ui.spacing_mut().item_spacing.x = 4.0;

    theme::nom_document(ui, &projet.carte.manifeste.nom, !projet.carte.sale.propre());
    ui.add_space(theme::espace::XS);
    if theme::bouton_outil(ui, ic::ANNULER, "", false)
        .on_hover_text("Annuler (Ctrl+Z)")
        .clicked()
    {
        outils::annuler(projet, edition);
    }
    if theme::bouton_outil(ui, ic::REFAIRE, "", false)
        .on_hover_text("Refaire (Ctrl+Y)")
        .clicked()
    {
        outils::refaire(projet, edition);
    }
    if theme::bouton_outil(ui, ic::ENREGISTRER, "", false)
        .on_hover_text("Enregistrer (Ctrl+S)")
        .clicked()
    {
        outils::enregistrer(projet, edition);
    }
    theme::separateur_vertical(ui);

    theme::segmente(
        ui,
        &mut edition.disposition,
        &[
            (Disposition::Plan, "Plan", "Plan seul (F1)"),
            (
                Disposition::Partagee,
                "Plan + 3D",
                "Plan et 3D côte à côte (Maj+Tab, F3). F dans le Plan : la 3D va au point sous la souris.",
            ),
            (
                Disposition::Perspective,
                "3D",
                "3D avec mini-carte (Tab, F2). Clic sur la mini-carte : l'agrandir. F : la 3D regarde le point sous \
                 la souris.",
            ),
        ],
    );
    if theme::bouton_outil(ui, ic::RECENTRER, l("Recentrer"), false)
        .on_hover_text("Recentrer le Plan et la 3D sur toute la carte")
        .clicked()
    {
        actions.recentrer = true;
    }
    // Point sur le bouton : une catégorie est cachée ou verrouillée (calques, S1).
    let libelle_affichage = match (compact, calques_restreints) {
        (true, false) => "",
        (true, true) => "•",
        (false, false) => "Affichage",
        (false, true) => "Affichage •",
    };
    let bulle_affichage = if calques_restreints {
        "Options d'affichage : distances de vue, détail, calques. • : une catégorie est cachée ou verrouillée."
    } else {
        "Options d'affichage : distances de vue, détail, calques visibles"
    };
    if theme::bouton_outil(ui, ic::AFFICHAGE, libelle_affichage, affichage_ouvert)
        .on_hover_text(bulle_affichage)
        .clicked()
    {
        actions.affichage = true;
    }
    theme::separateur_vertical(ui);
    aimant(ui, &mut edition.aimant, compact);
    let mesurer = edition.outil == Outil::Mesurer;
    if theme::bouton_outil(ui, ic::REGLE, if compact { "" } else { "Mesurer" }, mesurer)
        .on_hover_text("Mesurer : distance, dénivelé, pente, surface (clics ; double-clic ou Entrée pour figer, Échap pour effacer)")
        .clicked()
    {
        edition.points.clear();
        edition.mesure_figee = false;
        edition.outil = if mesurer { Outil::Selection } else { Outil::Mesurer };
    }
    theme::separateur_vertical(ui);

    let promenade = if edition.navigation {
        "Marcher sur le pont"
    } else {
        "Se promener"
    };
    if theme::bouton_outil(ui, ic::PROMENADE, l(promenade), edition.promenade)
        .on_hover_text(
            "Un personnage du jeu (1,65 m) marche là où regarde la caméra 3D : ZQSD, Maj pour courir. Pour juger \
             l'échelle des rues et des bâtiments. (P)",
        )
        .clicked()
    {
        edition.promenade = !edition.promenade;
    }
    if theme::bouton_outil(ui, ic::CONDUIRE, l("Conduire"), edition.conduite && !edition.vol)
        .on_hover_text(
            "Pose le véhicule de test (Aurex S9-R, ou MCF_MODELE) là où regarde la caméra 3D : Z / S gaz et frein, \
             Q / D direction, manette acceptée. Pas encore de collisions avec les bâtiments. (V)",
        )
        .clicked()
    {
        edition.vol = false;
        edition.conduite = !edition.conduite;
    }
    if theme::bouton_outil(ui, ic::PILOTER, l("Piloter"), edition.conduite && edition.vol)
        .on_hover_text(
            "Pose l'hélicoptère de test (Aurex H-5, ou MCF_MODELE_VOL) là où regarde la caméra 3D, rotor lancé : \
             Maj / Ctrl collectif, Z / S tangage, Q / D roulis, A / E palonnier, manette acceptée. Pas encore de \
             collisions avec les bâtiments. (Maj+V)",
        )
        .clicked()
    {
        edition.vol = !edition.conduite;
        edition.conduite = !edition.conduite;
    }
    if theme::bouton_outil(ui, ic::NAVIGUER, l("Naviguer"), edition.navigation)
        .on_hover_text(
            "Met le voilier pirate et la goélette à l'eau près de la vue 3D (la carte doit avoir une mer) : Q / D \
             barre, Z / S toile, Tab change de navire. (N)",
        )
        .clicked()
    {
        edition.navigation = !edition.navigation;
    }

    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        super::raccourcis::bouton(ui, &mut edition.aide_raccourcis, compact);
        super::bibliotheque::bouton(ui, etat_biblio, compact);
        let icone = match meteo_actuel {
            mcf_meteo::PresetMeteo::Clair => ic::SOLEIL,
            mcf_meteo::PresetMeteo::Nuageux => ic::NUAGEUX,
            mcf_meteo::PresetMeteo::Pluie => ic::PLUIE,
            mcf_meteo::PresetMeteo::Tempete => ic::TEMPETE,
            mcf_meteo::PresetMeteo::Neige => ic::NEIGE,
        };
        if theme::bouton_outil(ui, icone, l("Météo"), meteo_ouvert)
            .on_hover_text(
                "Heure du jour (cycle jour / nuit), pluie, neige, vent, sol mouillé, océan. F5 à F9 : Clair, \
                 Nuageux, Pluie, Tempête, Neige.",
            )
            .clicked()
        {
            actions.meteo = true;
        }
    });
    actions
}

/// Bouton de l'aimant ; ses pas (déplacement, hauteur, rotation) dans un menu à côté.
fn aimant(ui: &mut egui::Ui, a: &mut super::gizmo::Aimant, compact: bool) {
    if theme::bouton_outil(ui, crate::icones::AIMANT, if compact { "" } else { "Aimant" }, a.actif)
        .on_hover_text(
            "Accroche les déplacements, hauteurs et rotations des bâtiments et objets à des crans réguliers. \
             Coupé : tout est libre, au millimètre près. Alt tenu pendant un geste : libre aussi. Maj tenu pendant \
             un glisser : mouvement fin (dix fois plus lent).",
        )
        .clicked()
    {
        a.actif = !a.actif;
    }
    let rep = theme::bouton_outil(ui, crate::icones::CHEVRON_BAS, "", false).on_hover_text(format!(
        "Pas de l'aimant : {} m au sol, {} m en hauteur, {}°",
        a.pas_m, a.pas_y_m, a.pas_deg
    ));
    egui::Popup::menu(&rep).show(|ui| {
        theme::titre_section(ui, "Pas de l'aimant", Some("Un pas à 0 laisse cet axe libre."));
        theme::reglage(ui, "Au sol (X, Z)", |ui| {
            ui.add(
                egui::DragValue::new(&mut a.pas_m)
                    .range(0.0..=100.0)
                    .speed(0.01)
                    .min_decimals(2)
                    .max_decimals(3)
                    .suffix(" m"),
            )
        });
        theme::reglage(ui, "Hauteur (Y)", |ui| {
            ui.add(
                egui::DragValue::new(&mut a.pas_y_m)
                    .range(0.0..=10.0)
                    .speed(0.01)
                    .min_decimals(2)
                    .max_decimals(3)
                    .suffix(" m"),
            )
        });
        theme::reglage(ui, "Rotation", |ui| {
            ui.add(
                egui::DragValue::new(&mut a.pas_deg)
                    .range(0.0..=90.0)
                    .speed(0.1)
                    .max_decimals(2)
                    .suffix("°"),
            )
        });
        theme::titre_section(
            ui,
            "Aimant géométrique",
            Some("Sommet, croisement ou bord le plus proche (zones, rivières, lignes, bâti déplacé). 0 : coupé."),
        );
        theme::reglage(ui, "Tolérance", |ui| {
            ui.add(
                egui::DragValue::new(&mut a.tolerance_px)
                    .range(0.0..=super::gizmo::TOLERANCE_PX_MAX)
                    .speed(0.2)
                    .max_decimals(0)
                    .suffix(" px"),
            )
        });
    });
}

/// Titre de l'inspecteur (nom de la sélection), plus grand que les titres de section.
fn titre_inspecteur(ui: &mut egui::Ui, texte: impl Into<String>) -> egui::Response {
    ui.label(
        egui::RichText::new(texte.into())
            .font(theme::police_titre(15.0))
            .color(theme::couleur::TEXTE),
    )
}

/// Recentre les deux caméras sur la carte.
fn recentrer(m: &Manifeste, plan: &mut VuePlan, orbite: &mut Orbite) {
    let (a, b) = m.bornes();
    let c = Vec2::new(((a[0] + b[0]) * 0.5) as f32, ((a[1] + b[1]) * 0.5) as f32);
    let cote = (b[0] - a[0]).max(b[1] - a[1]) as f32;
    plan.centre = c;
    plan.m_par_px = cote / 700.0;
    orbite.cible = Vec3::new(c.x, 0.0, c.y);
    orbite.distance = cote * 0.9;
}

fn remplacer(
    projet: &mut Projet,
    edition: &mut Edition,
    carte: Carte,
    plan: &mut VuePlan,
    orbite: &mut Orbite,
) {
    recentrer(&carte.manifeste, plan, orbite);
    projet.carte = carte;
    edition.selection = Selection::Rien;
    edition.points.clear();
    edition.glisse = None;
    edition.reference_active = None;
    edition.reference_saisie = None;
    edition.releve.vider();
}

pub fn interface(
    mut contexts: EguiContexts,
    mut affichage: ResMut<super::affichage::Affichage>,
    mut calques: ResMut<super::calques::Calques>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
    mut zone: ResMut<ZoneVues>,
    mut plan: ResMut<VuePlan>,
    mut orbite: ResMut<Orbite>,
    dialogue: Res<Dialogue>,
    catalogue: Res<Catalogue>,
    mut deposes: MessageReader<FileDragAndDrop>,
    biblio: Res<super::bibliotheque::Catalogue>,
    mut etat_biblio: ResMut<super::bibliotheque::Etat>,
    mut meteo: ResMut<super::meteo::PanneauMeteo>,
    (pack, nature): (
        Res<super::marqueurs::CatalogueMarqueurs>,
        Res<super::nature::PalettesNature>,
    ),
    mut controle: ResMut<super::controle::PanneauControle>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let mut racine = egui::Ui::new(
        ctx.clone(),
        "racine".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(crate::moteur::zone(ctx)),
    );
    let (projet, edition) = (&mut *projet, &mut *edition);
    recevoir_fichiers(projet, edition, &dialogue, &mut deposes);
    let anciennes_portees = (affichage.distance_m, affichage.detail_m, affichage.routes_m);
    let anciens_calques = *calques;
    affichage
        .bypass_change_detection()
        .panneau(ctx, calques.bypass_change_detection());
    if anciens_calques != *calques {
        calques.set_changed();
    }
    if anciennes_portees != (affichage.distance_m, affichage.detail_m, affichage.routes_m) {
        affichage.set_changed();
    }

    egui::Panel::top("haut")
        .frame(theme::cadre_barre_outils())
        .exact_size(theme::HAUTEUR_BARRE_OUTILS)
        .show_separator_line(false)
        .show(&mut racine, |ui| {
            theme::rangee_barre(ui, theme::HAUTEUR_BARRE_OUTILS, |ui| {
                let actions = barre_outils(
                    ui,
                    projet,
                    edition,
                    affichage.ouvert,
                    calques.restreint(),
                    meteo.ouvert,
                    meteo.actuel,
                    &mut etat_biblio,
                );
                if actions.affichage {
                    affichage.ouvert = !affichage.ouvert;
                }
                if actions.meteo {
                    meteo.ouvert = !meteo.ouvert;
                }
                if actions.recentrer {
                    recentrer(&projet.carte.manifeste, &mut plan, &mut orbite);
                }
            });
        });

    egui::Panel::bottom("etat")
        .frame(theme::cadre_barre_etat())
        .exact_size(theme::HAUTEUR_BARRE_ETAT)
        .show_separator_line(false)
        .show(&mut racine, |ui| {
            theme::rangee_barre(ui, theme::HAUTEUR_BARRE_ETAT, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("scène {:.0} ms", edition.duree_scene_ms))
                            .small()
                            .color(theme::couleur::TEXTE_FAIBLE),
                    );
                    if let Some((p, h)) = edition.curseur {
                        ui.label(
                            egui::RichText::new(format!("x {:9.2}   z {:9.2}   alt {:7.2} m", p[0], p[1], h))
                                .monospace()
                                .size(12.0)
                                .color(theme::couleur::TEXTE_DOUX),
                        );
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let sens = if projet.erreur {
                            theme::Sens::Erreur
                        } else {
                            theme::Sens::Info
                        };
                        ui.label(egui::RichText::new(sens.icone()).small().color(sens.couleur()));
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&projet.message)
                                    .small()
                                    .color(theme::couleur::TEXTE_DOUX),
                            )
                            .truncate(),
                        );
                    });
                });
            });
        });

    egui::Panel::left("rail_etapes")
        .frame(egui::Frame::new().fill(theme::couleur::FOND_APP))
        .exact_size(LARGEUR_RAIL)
        .resizable(false)
        .show_separator_line(false)
        .show(&mut racine, |ui| {
            ui.add_space(theme::espace::S);
            ui.spacing_mut().item_spacing.y = 2.0;
            for e in Etape::TOUTES {
                if element_rail(ui, e, edition.etape == e).clicked() && edition.etape != e {
                    edition.aller_a(e);
                }
            }
        });

    egui::Panel::left("etapes")
        .frame(theme::cadre_panneau())
        .resizable(true)
        .default_size(360.0)
        .size_range(300.0..=620.0)
        .show(&mut racine, |ui| {
            let e = edition.etape;
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("{}", e.numero()))
                        .font(theme::police_titre(16.0))
                        .color(theme::couleur::ACCENT),
                );
                ui.label(
                    egui::RichText::new(e.nom())
                        .font(theme::police_titre(16.0))
                        .color(theme::couleur::TEXTE),
                );
            });
            theme::astuce(ui, e.resume());
            ui.add_space(theme::espace::XS);
            ui.separator();
            // Curseurs à la largeur du panneau : rien ne dépasse à droite.
            ui.spacing_mut().slider_width = (ui.available_width() - 200.0).clamp(60.0, 260.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .show(ui, |ui| match e {
                    Etape::Cadre => cadre(ui, projet, edition, &mut plan, &mut orbite, &dialogue),
                    Etape::Relief => etape_relief(ui, edition),
                    Etape::Eau => etape_eau(ui, edition),
                    Etape::Reseau => etape_reseau(ui, projet, edition, &calques),
                    Etape::Sol => sol_outils(ui, edition),
                    Etape::Nature => super::nature::panneau(ui, projet, edition, &nature),
                    Etape::Quartiers => etape_quartiers(ui, edition),
                    Etape::Bati => {
                        etape_bati(ui, projet, edition, &catalogue, &biblio, &mut etat_biblio);
                        marqueur_outils(ui, edition, &pack);
                    }
                    Etape::Export => etape_export(ui, projet, edition),
                });
        });

    egui::Panel::right("inspecteur")
        .frame(theme::cadre_panneau())
        .resizable(true)
        .default_size(310.0)
        .size_range(240.0..=520.0)
        .show(&mut racine, |ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 160.0).clamp(60.0, 220.0);
            theme::titre_panneau(ui, "Inspecteur", |_| {});
            ui.separator();
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    inspecteur(ui, projet, edition, &catalogue, &biblio, &pack);
                    ui.add_space(theme::espace::S);
                    egui::CollapsingHeader::new(
                        egui::RichText::new("CONTRÔLE")
                            .font(theme::police_titre(11.0))
                            .extra_letter_spacing(0.8)
                            .color(theme::couleur::TEXTE_FAIBLE),
                    )
                    .id_salt("controle")
                    .default_open(false)
                    .show(ui, |ui| {
                        super::controle::panneau(
                            ui,
                            &mut controle,
                            projet,
                            edition,
                            &mut plan,
                            &mut orbite,
                            &zone,
                            &catalogue,
                            &biblio,
                        )
                    });
                    egui::CollapsingHeader::new(
                        egui::RichText::new("STATISTIQUES")
                            .font(theme::police_titre(11.0))
                            .extra_letter_spacing(0.8)
                            .color(theme::couleur::TEXTE_FAIBLE),
                    )
                    .id_salt("statistiques")
                    .default_open(false)
                    .show(ui, |ui| statistiques(ui, projet));
                    egui::CollapsingHeader::new(
                        egui::RichText::new("HISTORIQUE")
                            .font(theme::police_titre(11.0))
                            .extra_letter_spacing(0.8)
                            .color(theme::couleur::TEXTE_FAIBLE),
                    )
                    .id_salt("historique")
                    .default_open(false)
                    .show(ui, |ui| {
                        let (passe, futur) = projet.carte.historique();
                        for l in futur.iter().rev().take(5) {
                            ui.label(
                                egui::RichText::new(*l)
                                    .color(theme::couleur::TEXTE_FAIBLE)
                                    .italics(),
                            );
                        }
                        for l in passe.iter().rev().take(15) {
                            ui.label(*l);
                        }
                    });
                });
        });

    super::bibliotheque::fenetre(ctx, &biblio, &mut etat_biblio, edition, &catalogue);
    super::raccourcis::fenetre(ctx, &mut edition.aide_raccourcis);

    let reste = racine.available_rect_before_wrap();
    zone.rect = Rect::new(reste.min.x, reste.min.y, reste.max.x, reste.max.y);
    // Pendant un glisser-déposer depuis la bibliothèque, egui garde le pointeur : seule compte alors la position (la
    // vignette flottante n'est pas saisissable), pour que la carte vise le point de dépôt.
    zone.souris_sur_ui =
        ctx.is_pointer_over_egui() || (ctx.egui_wants_pointer_input() && !etat_biblio.tire());
    zone.clavier_ui = ctx.egui_wants_keyboard_input();
    Ok(())
}

fn cadre(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    edition: &mut Edition,
    plan: &mut VuePlan,
    orbite: &mut Orbite,
    dialogue: &Dialogue,
) {
    theme::titre_section(ui, "Nouvelle carte", None);
    ui.horizontal_wrapped(|ui| {
        ui.label("Nom");
        ui.text_edit_singleline(&mut edition.nouveau_nom);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Côté");
        // Saisie libre en km (taper « 32 » pour 32 km), arrondie au multiple de tuile en sortant du champ.
        let mut km = edition.nouvelle_taille / 1000.0;
        let reponse = ui.add(
            egui::DragValue::new(&mut km)
                .range(0.256..=mcf_carte::manifeste::TAILLE_MAX_M / 1000.0)
                .speed(0.05)
                .max_decimals(3)
                .suffix(" km"),
        );
        if reponse.changed() {
            edition.nouvelle_taille = km * 1000.0;
        }
        if !reponse.has_focus() {
            edition.nouvelle_taille = Manifeste::arrondir_taille(edition.nouvelle_taille);
        }
    })
    .response
    .on_hover_text("Côté de la carte carrée, 0,256 à 32,768 km (arrondi à 256 m). Double-clic pour taper.");
    let resolution = Manifeste::resolution_pour(edition.nouvelle_taille);
    let (couleur, texte) = if resolution > 1.0 {
        (
            egui::Color32::from_rgb(220, 160, 60),
            format!("Très grande carte : relief à {resolution} m par point (garde-fou mémoire).",),
        )
    } else if edition.nouvelle_taille > 2048.0 {
        (
            egui::Color32::from_rgb(220, 160, 60),
            "Grande carte : sculpture plus lente (relief à 1 m).".to_owned(),
        )
    } else {
        (
            ui.visuals().weak_text_color(),
            "Relief à 1 m par point.".to_owned(),
        )
    };
    ui.label(egui::RichText::new(texte).small().color(couleur));
    // Plage d'altitude fixée à la création (codage 16 bits du relief : 4 096 m d'écart au plus).
    ui.horizontal_wrapped(|ui| {
        ui.label("Altitudes");
        let (bas, haut) = &mut edition.nouvelle_plage_m;
        ui.add(
            egui::DragValue::new(bas)
                .range(-1000.0..=8999.0)
                .speed(1.0)
                .suffix(" m"),
        );
        ui.label("à");
        ui.add(
            egui::DragValue::new(haut)
                .range(-999.0..=9000.0)
                .speed(1.0)
                .suffix(" m"),
        );
    })
    .response
    .on_hover_text(
        "Plus bas et plus haut point possibles de la carte (fond marin, sommets). Écart de 4 096 m au plus ; \
         précision du relief = écart / 65 535.",
    );
    let (bas, haut) = edition.nouvelle_plage_m;
    ui.label(
        egui::RichText::new(format!(
            "Précision du relief : {:.1} cm.",
            (haut - bas) / 65_535.0 * 100.0
        ))
        .small()
        .weak(),
    );
    if ui.button("Créer (vierge, plate)").clicked() {
        edition.nouvelle_taille = Manifeste::arrondir_taille(edition.nouvelle_taille);
        let nom = edition.nouveau_nom.trim().to_owned();
        let mut manifeste = Manifeste::nouveau(&nom, edition.nouvelle_taille);
        (manifeste.altitude_min_m, manifeste.altitude_max_m) = edition.nouvelle_plage_m;
        if !mcf_carte::manifeste::nom_sur(&nom) {
            projet.echec("Nom refusé : minuscules, chiffres, « _ » et « - » seulement (64 au plus).");
        } else {
            match Carte::nouvelle(manifeste) {
                Ok(c) => {
                    remplacer(projet, edition, c, plan, orbite);
                    edition.chemin.clear();
                    // On reste dans le Cadre : c'est là qu'on importe et cale les calques de référence.
                    projet.succes("Carte créée", format!(
                        "Carte « {nom} » créée. Importez un calque de référence si besoin, puis passez au relief."
                    ));
                }
                Err(e) => projet.echec(e),
            }
        }
    }
    ui.separator();
    theme::titre_section(ui, "Fichier", None);
    ui.label("Dossier du projet de carte");
    ui.horizontal_wrapped(|ui| {
        ui.text_edit_singleline(&mut edition.chemin);
        if ui
            .add_enabled(!dialogue.ouvert(), egui::Button::new("Parcourir…"))
            .clicked()
        {
            dialogue.ouvrir(Cible::DossierProjet);
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button("Ouvrir").clicked() {
            let chemin = PathBuf::from(edition.chemin.trim());
            if !projet.carte.sale.propre() && !projet.erreur {
                projet.attention(
                    "Modifications non enregistrées : enregistrez, ou cliquez encore pour les abandonner.",
                );
            } else {
                match Carte::ouvrir(&chemin) {
                    Ok(c) => {
                        remplacer(projet, edition, c, plan, orbite);
                        projet.succes("Carte ouverte", format!("Depuis {}.", chemin.display()));
                    }
                    Err(e) => projet.echec(format!("Ouverture refusée : {e}")),
                }
            }
        }
        if ui.button("Enregistrer ici").clicked() {
            outils::enregistrer(projet, edition);
        }
    });
    match &projet.carte.dossier {
        Some(d) => ui.label(egui::RichText::new(format!("Projet : {}", d.display())).small()),
        None => ui.label(
            egui::RichText::new("Pas encore enregistrée : indiquez un dossier neuf ou vide.")
                .small()
                .weak(),
        ),
    };
    if ui.button("Recharger la carte de test").clicked() {
        match mcf_carte::carte_de_test::construire() {
            Ok(c) => {
                remplacer(projet, edition, c, plan, orbite);
                projet.info("Carte de test rechargée.");
            }
            Err(e) => projet.echec(e),
        }
    }
    ui.separator();
    calques_reference(ui, projet, edition, dialogue);
    super::releve::panneau(ui, projet, edition, plan);
    ui.separator();
    theme::titre_section(ui, "Carte", None);
    let m = projet.carte.manifeste.clone();
    // Renommer la carte (E6 point 5) : nom affiché et champ `nom` du manifeste ; le dossier ne change pas.
    ui.horizontal_wrapped(|ui| {
        ui.label("Nom");
        ui.add(
            egui::TextEdit::singleline(&mut edition.nom_carte)
                .hint_text(m.nom.as_str())
                .desired_width(180.0),
        );
        if ui
            .button("Renommer la carte")
            .on_hover_text(
                "Minuscules, chiffres, « _ » et « - », 64 caractères au plus. Le dossier de la carte ne change pas. \
                 Ctrl+Z pour revenir au nom d'avant.",
            )
            .clicked()
        {
            let nom = edition.nom_carte.trim().to_owned();
            match projet.carte.renommer(&nom) {
                Ok(true) => {
                    edition.nom_carte.clear();
                    projet.info(format!("Carte renommée « {nom} ». Enregistrer pour le garder."));
                }
                Ok(false) => projet.info("Même nom : rien à changer."),
                Err(e) => projet.echec(format!("Renommer : {e}.")),
            }
        }
    });
    egui::Grid::new("manifeste").num_columns(2).show(ui, |ui| {
        ui.label("Emprise");
        ui.label(format!("{} × {} m", m.taille_m[0], m.taille_m[1]));
        ui.end_row();
        ui.label("Tuiles");
        ui.label(format!("{} m, relief à {} m", m.tuile_m, m.resolution_relief_m));
        ui.end_row();
        ui.label("Altitudes");
        ui.label(format!("{} à {} m", m.altitude_min_m, m.altitude_max_m));
        ui.end_row();
    });
    let mut avec_eau = m.niveau_eau_m.is_some();
    let mut niveau = m.niveau_eau_m.unwrap_or(0.0);
    let mut change = ui
        .checkbox(&mut avec_eau, "Mer / lac (niveau d'eau global)")
        .changed();
    if avec_eau {
        let r = theme::curseur_options(
            ui,
            "Niveau",
            &mut niveau,
            m.altitude_min_m..=50.0,
            "m",
            crate::theme::OptionsCurseur {
                valider_a_la_fin: true,
                ..Default::default()
            },
        );
        change |= r.drag_stopped() || (r.changed() && !r.dragged());
    }
    if change {
        let cible = avec_eau.then_some(niveau);
        let r = projet.carte.modifier("Niveau d'eau", |tx| {
            tx.manifeste_mut().niveau_eau_m = cible;
            Ok(())
        });
        projet.resultat(r, |()| "Niveau d'eau modifié.".into());
    }
}

/// Icône et bulle de chaque pinceau de relief.
fn infos_pinceau(p: Pinceau) -> (&'static str, &'static str) {
    use crate::icones as ic;
    match p {
        Pinceau::Lever => (ic::FLECHE_HAUT, "Monter le terrain sous le pinceau."),
        Pinceau::Abaisser => (ic::FLECHE_BAS, "Creuser le terrain sous le pinceau."),
        Pinceau::Lisser => (ic::EAU, "Adoucir les pentes et les arêtes."),
        Pinceau::Aplanir => (
            ic::REGLE,
            "Ramener le terrain à une altitude cible (Ctrl+clic : prendre l'altitude sous la souris).",
        ),
        Pinceau::Naturel => (
            ic::RELIEF,
            "Relief naturel : bosses et creux fractals, pour casser l'aspect lisse.",
        ),
    }
}

fn etape_relief(ui: &mut egui::Ui, edition: &mut Edition) {
    theme::titre_section(
        ui,
        "Pinceaux",
        Some(
            "Clic gauche maintenu : sculpter (un geste = une annulation). Les routes sont peintes sur le terrain : \
             leur tracé ne modifie pas le relief.",
        ),
    );
    let elements: Vec<(Pinceau, &str, &str, &str)> = Pinceau::TOUS
        .into_iter()
        .map(|p| {
            let (icone, bulle) = infos_pinceau(p);
            (p, icone, p.nom(), bulle)
        })
        .collect();
    if let Some(p) = theme::tuiles(ui, &elements, |p| edition.outil == Outil::Pinceau(p), 78.0) {
        edition.outil = Outil::Pinceau(p);
    }
    theme::titre_section(ui, "Réglages", None);
    // Jusqu'à 2 km (borne de `Carte::pinceau`) : sur une carte de 32 km, un massif se modèle à grands traits.
    theme::curseur(ui, "Rayon", &mut edition.rayon, 2.0..=2000.0, "m", true);
    let (max, libelle, unite) = match edition.outil {
        Outil::Pinceau(Pinceau::Lisser | Pinceau::Aplanir) => (4.0, "Force", ""),
        _ => (150.0, "Vitesse", "m/s"),
    };
    edition.force = edition.force.min(max);
    theme::curseur(ui, libelle, &mut edition.force, 0.1..=max, unite, false);
    if edition.outil == Outil::Pinceau(Pinceau::Aplanir) {
        theme::reglage(ui, "Altitude cible", |ui| {
            ui.add(egui::DragValue::new(&mut edition.cible).suffix(" m").speed(0.1))
                .on_hover_text("Ctrl+clic sur la carte : prendre l'altitude sous la souris.")
        });
    }
}

/// Étape Eau : rivières, cascades, grottes et souterrains.
fn etape_eau(ui: &mut egui::Ui, edition: &mut Edition) {
    use crate::icones as ic;
    theme::titre_section(
        ui,
        "Outils",
        Some(
            "Rivière : l'eau ne remonte jamais ; le lit est creusé sous le terrain sans toucher au relief sculpté \
             (supprimer la rivière le rend). Toute chute raide de plus de 1,5 m devient une cascade.\n\nGrotte : le \
             terrain est percé là où il traverse la grotte. Promenade (P) : on entre à pied.\n\nSélection : glissez \
             les points (le blanc est la source / l'entrée). Suppr : supprimer.",
        ),
    );
    let elements = [
        (
            Outil::Riviere,
            ic::RIVIERE,
            "Rivière",
            "Clics de la source vers l'embouchure, double-clic ou Entrée pour finir.",
        ),
        (
            Outil::Cascade,
            ic::CASCADE,
            "Cascade",
            "Clic sur une rivière : l'eau y chute de la hauteur choisie.",
        ),
        (
            Outil::Grotte,
            ic::GROTTE,
            "Souterrain",
            "Grotte, tunnel, galerie : premier clic à l'entrée (au pied d'une pente), puis le chemin sous terre.",
        ),
        (
            Outil::Selection,
            ic::SELECTION,
            "Sélection",
            "Choisir une rivière ou une grotte pour la régler.",
        ),
    ];
    if let Some(o) = theme::tuiles(ui, &elements, |o| edition.outil == o, 74.0) {
        edition.outil = o;
        edition.points.clear();
    }
    match edition.outil {
        Outil::Riviere => {
            theme::titre_section(ui, "Rivière", None);
            theme::curseur(
                ui,
                "Largeur",
                &mut edition.largeur_riviere,
                1.0..=200.0,
                "m",
                true,
            );
            theme::curseur(
                ui,
                "Profondeur",
                &mut edition.profondeur_riviere,
                0.2..=20.0,
                "m",
                true,
            );
            points_poses(ui, edition);
        }
        Outil::Cascade => {
            theme::titre_section(ui, "Cascade", None);
            theme::curseur(
                ui,
                "Hauteur",
                &mut edition.hauteur_cascade,
                0.5..=300.0,
                "m",
                true,
            );
        }
        Outil::Grotte => {
            theme::titre_section(ui, "Souterrain", None);
            souterrain_reglages(ui, edition);
        }
        _ => {}
    }
}

/// Nombre de points d'un tracé en cours.
fn points_poses(ui: &mut egui::Ui, edition: &Edition) {
    if !edition.points.is_empty() {
        theme::astuce(
            ui,
            format!(
                "{} point{} posé{} — Entrée ou double-clic pour finir, Retour arrière pour retirer le dernier.",
                edition.points.len(),
                if edition.points.len() > 1 { "s" } else { "" },
                if edition.points.len() > 1 { "s" } else { "" },
            ),
        );
    }
}

/// Étape Sol : revêtements (bitume, gravier, dalles…) peints sur le terrain, au pinceau ou par zone.
fn sol_outils(ui: &mut egui::Ui, edition: &mut Edition) {
    use mcf_carte::peinture::Surface;
    let actuel = match edition.outil {
        Outil::PeindreSol(s) | Outil::ZoneSol(s) => Some(s),
        _ => None,
    };
    let zone = matches!(edition.outil, Outil::ZoneSol(_));
    theme::titre_section(
        ui,
        "Mode",
        Some("Le revêtement épouse le relief et les terrassements : peindre après avoir réglé le terrain."),
    );
    let mut mode = zone;
    if theme::segmente(
        ui,
        &mut mode,
        &[
            (false, "Pinceau", "Peindre à main levée, clic maintenu."),
            (
                true,
                "Zone",
                "Cliquer le contour d'une place ou d'un quai, puis remplir.",
            ),
        ],
    ) {
        let s = actuel.unwrap_or(Some(Surface::TOUTES[0]));
        edition.outil = if mode {
            Outil::ZoneSol(s)
        } else {
            Outil::PeindreSol(s)
        };
        edition.points.clear();
    }
    theme::titre_section(ui, "Revêtement", None);
    ui.spacing_mut().item_spacing.y = 2.0;
    for s in Surface::TOUTES.into_iter().map(Some).chain([None]) {
        let (couleur, nom) = match s {
            Some(s) => {
                let [r, g, b] = s.couleur_plan();
                (egui::Color32::from_rgb(r, g, b), s.nom())
            }
            None => (theme::couleur::CHAMP, "Gomme (retirer le revêtement)"),
        };
        if theme::choix_pastille(ui, couleur, nom, actuel == Some(s)).clicked() {
            edition.outil = if mode {
                Outil::ZoneSol(s)
            } else {
                Outil::PeindreSol(s)
            };
        }
    }
    ui.spacing_mut().item_spacing.y = 6.0;
    theme::titre_section(ui, "Réglages", None);
    if mode {
        theme::curseur(
            ui,
            "Fondu du bord",
            &mut edition.sol_fondu,
            0.0..=mcf_carte::peinture::FONDU_MAX_M,
            "m",
            false,
        );
        aide(
            ui,
            &[
                "Clics : contour de la place ou du quai ; double-clic ou Entrée pour remplir, Retour arrière : retirer \
                 le dernier point.",
            ],
        );
        points_poses(ui, edition);
    } else {
        theme::curseur(
            ui,
            "Rayon",
            &mut edition.sol_rayon,
            mcf_carte::peinture::RAYON_MIN_M * 2.0..=mcf_carte::peinture::RAYON_MAX_M,
            "m",
            true,
        );
        theme::curseur(
            ui,
            "Dureté du bord",
            &mut edition.sol_durete,
            0.0..=1.0,
            "",
            false,
        );
        theme::curseur(ui, "Débit", &mut edition.sol_debit, 0.05..=1.0, "", false);
        aide(
            ui,
            &[
                "Clic maintenu : peindre (un geste = une annulation). Ctrl+clic : prendre le revêtement sous la \
                 souris.",
                "Un bord doux sème le revêtement (gravier qui déborde) ; un bord dur fait une limite nette.",
            ],
        );
    }
}

/// Marqueurs (dans l'étape Bâti : un marqueur se pose à côté du lieu qu'il désigne).
fn marqueur_outils(ui: &mut egui::Ui, edition: &mut Edition, pack: &super::marqueurs::CatalogueMarqueurs) {
    theme::titre_section(
        ui,
        "Marqueurs",
        Some("Clic : pose un marqueur nommé. Sélection : glisser un marqueur. Suppr : supprimer."),
    );
    let actif = edition.outil == Outil::Marqueur;
    if theme::bouton_outil(ui, crate::icones::MARQUEUR, "Poser un marqueur", actif).clicked() {
        edition.outil = if actif { Outil::Selection } else { Outil::Marqueur };
        edition.points.clear();
    }
    if !actif {
        return;
    }
    theme::reglage(ui, "Nom", |ui| {
        ui.add(
            egui::TextEdit::singleline(&mut edition.nom_marqueur)
                .char_limit(64)
                .desired_width(f32::INFINITY),
        )
    });
    let avant = pack.icone(&edition.icone_marqueur).map(|i| i.nom.clone());
    let Edition {
        selecteur_marqueur,
        icone_marqueur,
        couleur_marqueur,
        ..
    } = edition;
    let (icone, _) =
        super::marqueurs::choisir(ui, pack, selecteur_marqueur, icone_marqueur, couleur_marqueur);
    if icone && let Some(i) = pack.icone(&edition.icone_marqueur) {
        // Nom proposé = le nom de l'icône, tant qu'on ne l'a pas changé à la main.
        if avant.as_deref().is_none_or(|a| a == edition.nom_marqueur) {
            edition.nom_marqueur = i.nom.clone();
        }
        // Couleur de la famille, tant qu'on garde la couleur par défaut.
        if edition.couleur_marqueur == mcf_carte::paysage::COULEUR_DEFAUT {
            edition.couleur_marqueur = super::marqueurs::couleur_categorie(&i.categorie);
        }
    }
}

/// Réglages de l'outil souterrain : genre, mode (entrée à l'air libre ou enterré), section.
fn souterrain_reglages(ui: &mut egui::Ui, edition: &mut Edition) {
    use mcf_carte::paysage::GenreSouterrain;
    let avant = edition.genre_souterrain;
    egui::ComboBox::from_id_salt("genre_souterrain")
        .selected_text(avant.nom())
        .show_ui(ui, |ui| {
            for g in GenreSouterrain::TOUS {
                let [r, v, b] = g.couleur();
                ui.horizontal(|ui| {
                    pastille(ui, [r, v, b]);
                    ui.selectable_value(&mut edition.genre_souterrain, g, g.nom());
                });
            }
        });
    if edition.genre_souterrain != avant {
        (edition.largeur_grotte, edition.hauteur_grotte) = edition.genre_souterrain.section_defaut();
    }
    ui.horizontal(|ui| {
        let tunnel = edition.genre_souterrain == mcf_carte::paysage::GenreSouterrain::Tunnel;
        ui.radio_value(
            &mut edition.souterrain_enterre,
            false,
            if tunnel {
                "Entrée et sortie"
            } else {
                "Entrée au 1er point"
            },
        )
        .on_hover_text(if tunnel {
            "Placez le premier et le dernier point au pied de chaque versant."
        } else {
            "Le premier clic perce le terrain."
        });
        ui.radio_value(&mut edition.souterrain_enterre, true, "Enterré")
            .on_hover_text("Aucune ouverture : la voûte suit le terrain à la profondeur choisie.");
    });
    if edition.souterrain_enterre {
        theme::curseur(
            ui,
            "Profondeur",
            &mut edition.profondeur_souterrain,
            1.0..=200.0,
            "m",
            true,
        )
        .on_hover_text("Profondeur sous le terrain.");
    }
    theme::curseur(ui, "Largeur", &mut edition.largeur_grotte, 2.0..=60.0, "m", false);
    theme::curseur(ui, "Hauteur", &mut edition.hauteur_grotte, 2.0..=40.0, "m", false);
    if !edition.points.is_empty() {
        ui.label(format!("{} point(s) posé(s).", edition.points.len()));
    }
}

/// Valeur réglée à la souris ou au clavier : rendue une seule fois, au relâchement ou à la saisie (une seule étape
/// d'historique par geste). Pendant le geste, la valeur est gardée dans la mémoire d'egui.
fn reglage(
    ui: &mut egui::Ui,
    cle: egui::Id,
    actuel: f64,
    plage: std::ops::RangeInclusive<f64>,
    suffixe: &str,
    vitesse: f64,
) -> Option<f64> {
    let mut v = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(cle, || actuel));
    let r = ui.add(
        egui::DragValue::new(&mut v)
            .range(plage)
            .update_while_editing(false)
            .suffix(suffixe)
            .speed(vitesse)
            .max_decimals(2),
    );
    if r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged() && !r.has_focus()) {
        ui.data_mut(|d| d.remove::<f64>(cle));
        return (v != actuel).then_some(v);
    }
    if r.dragged() || r.has_focus() {
        ui.data_mut(|d| d.insert_temp(cle, v));
    } else {
        ui.data_mut(|d| d.remove::<f64>(cle));
    }
    None
}

/// Nom d'une rivière, d'une grotte ou d'un marqueur (saisi puis validé).
fn nom_paysage(ui: &mut egui::Ui, edition: &mut Edition, id: mcf_carte::Id, actuel: &str) -> Option<String> {
    let mut texte = match &edition.nom_saisi {
        Some((i, t)) if *i == id => t.clone(),
        _ => actuel.to_owned(),
    };
    let mut valider = false;
    ui.horizontal(|ui| {
        ui.label("Nom");
        let r = ui.add(
            egui::TextEdit::singleline(&mut texte)
                .char_limit(64)
                .desired_width(150.0),
        );
        valider = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        valider |= ui.button("Valider").clicked();
    });
    if valider {
        edition.nom_saisi = None;
        return (texte != actuel).then_some(texte);
    }
    edition.nom_saisi = (texte != actuel).then_some((id, texte));
    None
}

/// Applique `f` au marqueur `id` dans une transaction (validée : bornes de `mcf_carte::paysage`).
fn modifier_marqueur(
    projet: &mut Projet,
    id: mcf_carte::Id,
    libelle: &str,
    f: impl FnOnce(&mut mcf_carte::paysage::Marqueur),
) {
    let r = projet.carte.modifier(libelle, |tx| {
        f(tx.paysage()
            .marqueurs
            .get_mut(&id)
            .ok_or("marqueur introuvable")?);
        Ok(())
    });
    projet.resultat(r, |()| format!("{libelle} : fait."));
}

/// Partie « jeu » d'un marqueur (B-02) : type, lacet et propriétés, lus par le jeu (`mcf_monde::Monde::marqueurs`).
fn jeu_marqueur(ui: &mut egui::Ui, projet: &mut Projet, id: mcf_carte::Id, m: &mcf_carte::paysage::Marqueur) {
    use mcf_carte::paysage::{MAX_CLE, MAX_PROPRIETES, MAX_VALEUR, TYPES_CONNUS};
    ui.separator();
    ui.label(egui::RichText::new("Jeu").strong());
    ui.horizontal(|ui| {
        ui.label("Type");
        let mut genre = m.genre.clone();
        egui::ComboBox::from_id_salt(("type_marqueur", id))
            .selected_text(if genre.is_empty() {
                "aucun (repère)"
            } else {
                genre.as_str()
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut genre, String::new(), "aucun (repère)");
                for t in TYPES_CONNUS {
                    ui.selectable_value(&mut genre, t.to_owned(), t);
                }
            });
        if genre != m.genre {
            modifier_marqueur(projet, id, "Type d'un marqueur", |x| x.genre = genre);
        }
    });
    let _ = ui
        .horizontal(|ui| {
            ui.label("Lacet");
            if let Some(l) = reglage(
                ui,
                egui::Id::new(("lacet_marqueur", id)),
                m.lacet_deg,
                0.0..=359.99,
                " °",
                1.0,
            ) {
                modifier_marqueur(projet, id, "Lacet d'un marqueur", |x| {
                    x.lacet_deg = l.rem_euclid(360.0);
                });
            }
        })
        .response
        .on_hover_text("Rotation autour de la verticale ; à 0 °, l'avant regarde vers le sud (+Z).");
    ui.label(format!("Propriétés ({}/{MAX_PROPRIETES})", m.proprietes.len()));
    for (cle, valeur) in &m.proprietes {
        ui.horizontal(|ui| {
            ui.label(cle);
            let cle_saisie = egui::Id::new(("valeur_marqueur", id, cle.as_str()));
            let mut texte = ui.data_mut(|d| {
                d.get_temp_mut_or_insert_with(cle_saisie, || valeur.clone())
                    .clone()
            });
            let r = ui.add(
                egui::TextEdit::singleline(&mut texte)
                    .char_limit(MAX_VALEUR)
                    .desired_width(140.0),
            );
            if r.lost_focus() {
                ui.data_mut(|d| d.remove::<String>(cle_saisie));
                if texte != *valeur {
                    let cle = cle.clone();
                    modifier_marqueur(projet, id, "Propriété d'un marqueur", |x| {
                        x.proprietes.insert(cle, texte);
                    });
                }
            } else if r.has_focus() {
                ui.data_mut(|d| d.insert_temp(cle_saisie, texte));
            } else {
                ui.data_mut(|d| d.remove::<String>(cle_saisie));
            }
            if ui
                .small_button("✕")
                .on_hover_text("Retirer la propriété")
                .clicked()
            {
                let cle = cle.clone();
                modifier_marqueur(projet, id, "Retirer une propriété", |x| {
                    x.proprietes.remove(&cle);
                });
            }
        });
    }
    // Propriétés attendues par le jeu pour un comptoir (doc 26 du jeu, B-02) : ajout en un clic.
    if m.genre == "comptoir" {
        ui.horizontal(|ui| {
            for cle in ["magasin", "batiment", "pnj"] {
                if !m.proprietes.contains_key(cle) && ui.small_button(format!("+ {cle}")).clicked() {
                    modifier_marqueur(projet, id, "Ajouter une propriété", |x| {
                        x.proprietes.insert(cle.to_owned(), String::new());
                    });
                }
            }
        });
    }
    ui.horizontal(|ui| {
        let cle_saisie = egui::Id::new(("nouvelle_cle_marqueur", id));
        let mut nouvelle = ui.data_mut(|d| d.get_temp_mut_or_default::<String>(cle_saisie).clone());
        ui.add(
            egui::TextEdit::singleline(&mut nouvelle)
                .char_limit(MAX_CLE)
                .hint_text("nouvelle clé")
                .desired_width(120.0),
        );
        ui.data_mut(|d| d.insert_temp(cle_saisie, nouvelle.clone()));
        let cle = nouvelle.trim().to_owned();
        if ui
            .add_enabled(!cle.is_empty(), egui::Button::new("Ajouter"))
            .on_hover_text("Clé : minuscules, chiffres, _ ou -")
            .clicked()
        {
            ui.data_mut(|d| d.remove::<String>(cle_saisie));
            modifier_marqueur(projet, id, "Ajouter une propriété", |x| {
                x.proprietes.entry(cle).or_default();
            });
        }
    });
}

fn inspecteur_paysage(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    edition: &mut Edition,
    pack: &super::marqueurs::CatalogueMarqueurs,
) {
    match edition.selection.clone() {
        Selection::Marqueur(id) => {
            let Some(m) = projet.carte.paysage.marqueurs.get(&id).cloned() else {
                return;
            };
            let nom_icone = pack.icone(&m.icone).map_or("?", |i| i.nom.as_str()).to_owned();
            titre_inspecteur(ui, format!("Marqueur · {nom_icone}"));
            if let Some(nom) = nom_paysage(ui, edition, id, &m.nom) {
                let r = projet.carte.modifier("Renommer un marqueur", |tx| {
                    let x = tx
                        .paysage()
                        .marqueurs
                        .get_mut(&id)
                        .ok_or("marqueur introuvable")?;
                    x.nom = nom.trim().to_owned();
                    Ok(())
                });
                projet.resultat(r, |()| "Marqueur renommé.".into());
            }
            let (mut icone, mut couleur) = (m.icone.clone(), m.couleur);
            let (ic, co) = super::marqueurs::choisir(
                ui,
                pack,
                &mut edition.selecteur_marqueur,
                &mut icone,
                &mut couleur,
            );
            if ic || (co && !ui.input(|i| i.pointer.any_down())) {
                let r = projet.carte.modifier("Changer l'icône d'un marqueur", |tx| {
                    let x = tx
                        .paysage()
                        .marqueurs
                        .get_mut(&id)
                        .ok_or("marqueur introuvable")?;
                    x.icone = icone.clone();
                    x.couleur = couleur;
                    Ok(())
                });
                projet.resultat(r, |()| "Icône changée.".into());
            }
            ui.horizontal(|ui| {
                ui.label("x");
                if let Some(x) = reglage(
                    ui,
                    egui::Id::new(("mx", id)),
                    m.position[0],
                    -1e6..=1e6,
                    " m",
                    0.5,
                ) {
                    let r = projet.carte.modifier("Déplacer un marqueur", |tx| {
                        tx.paysage()
                            .marqueurs
                            .get_mut(&id)
                            .ok_or("marqueur introuvable")?
                            .position[0] = x;
                        Ok(())
                    });
                    projet.resultat(r, |()| "Marqueur déplacé.".into());
                }
                ui.label("z");
                if let Some(z) = reglage(
                    ui,
                    egui::Id::new(("mz", id)),
                    m.position[1],
                    -1e6..=1e6,
                    " m",
                    0.5,
                ) {
                    let r = projet.carte.modifier("Déplacer un marqueur", |tx| {
                        tx.paysage()
                            .marqueurs
                            .get_mut(&id)
                            .ok_or("marqueur introuvable")?
                            .position[1] = z;
                        Ok(())
                    });
                    projet.resultat(r, |()| "Marqueur déplacé.".into());
                }
            });
            jeu_marqueur(ui, projet, id, &m);
            ui.label("Note");
            let mut note = match &edition.note_saisie {
                Some((i, t)) if *i == id => t.clone(),
                _ => m.note.clone(),
            };
            ui.add(
                egui::TextEdit::multiline(&mut note)
                    .char_limit(mcf_carte::paysage::MAX_NOTE)
                    .desired_rows(3),
            );
            if note != m.note {
                if ui.button("Enregistrer la note").clicked() {
                    let r = projet.carte.modifier("Note d'un marqueur", |tx| {
                        tx.paysage()
                            .marqueurs
                            .get_mut(&id)
                            .ok_or("marqueur introuvable")?
                            .note = note.clone();
                        Ok(())
                    });
                    projet.resultat(r, |()| "Note enregistrée.".into());
                    edition.note_saisie = None;
                } else {
                    edition.note_saisie = Some((id, note));
                }
            }
            ui.label(
                egui::RichText::new(
                    "Les notes sont enregistrées avec la carte : pas de données personnelles.",
                )
                .small()
                .weak(),
            );
            if ui.button("Supprimer le marqueur").clicked() {
                outils::supprimer(projet, edition);
            }
        }
        Selection::Riviere(id) => {
            let Some(r) = projet.carte.paysage.rivieres.get(&id).cloned() else {
                return;
            };
            titre_inspecteur(ui, "Rivière");
            if let Some(nom) = nom_paysage(ui, edition, id, &r.nom) {
                let res = projet.carte.modifier("Renommer une rivière", |tx| {
                    tx.paysage()
                        .rivieres
                        .get_mut(&id)
                        .ok_or("rivière introuvable")?
                        .nom = nom.trim().to_owned();
                    Ok(())
                });
                projet.resultat(res, |()| "Rivière renommée.".into());
            }
            let mut largeur = None;
            let mut profondeur = None;
            egui::Grid::new("riviere").num_columns(2).show(ui, |ui| {
                ui.label("Largeur");
                largeur = reglage(ui, egui::Id::new(("rl", id)), r.largeur_m, 1.0..=200.0, " m", 0.1);
                ui.end_row();
                ui.label("Profondeur");
                profondeur = reglage(
                    ui,
                    egui::Id::new(("rp", id)),
                    r.profondeur_m,
                    0.2..=20.0,
                    " m",
                    0.05,
                );
                ui.end_row();
            });
            if largeur.is_some() || profondeur.is_some() {
                let res = projet.carte.modifier("Régler une rivière", |tx| {
                    let x = tx.paysage().rivieres.get_mut(&id).ok_or("rivière introuvable")?;
                    x.largeur_m = largeur.unwrap_or(x.largeur_m);
                    x.profondeur_m = profondeur.unwrap_or(x.profondeur_m);
                    Ok(())
                });
                projet.resultat(res, |()| "Rivière réglée.".into());
            }
            let infos = projet.carte.derive().rivieres.get(&id).map(|(_, p)| {
                (
                    p.abscisses.last().copied().unwrap_or(0.0),
                    p.eau.first().copied().unwrap_or(0.0) - p.eau.last().copied().unwrap_or(0.0),
                    p.cascades.len(),
                )
            });
            if let Some((longueur, denivele, cascades)) = infos {
                ui.label(format!(
                    "{longueur:.0} m de long, {denivele:.1} m de dénivelé, {cascades} cascade(s) en tout."
                ));
            }
            let (longueur, niveaux, contre_pentes) = projet
                .carte
                .derive()
                .rivieres
                .get(&id)
                .map(|(_, p)| {
                    let niveaux: Vec<_> = r
                        .cascades
                        .iter()
                        .map(|c| {
                            let i = p
                                .abscisses
                                .partition_point(|s| *s < c.distance_m)
                                .min(p.eau.len().saturating_sub(1));
                            // Une chute historique applique sa hauteur au premier échantillon après A.
                            let i = if c.fin_m.is_none() { i.saturating_sub(1) } else { i };
                            p.eau.get(i).copied().unwrap_or(0.0)
                        })
                        .collect();
                    (
                        p.abscisses.last().copied().unwrap_or(0.0),
                        niveaux,
                        p.contre_pentes.len(),
                    )
                })
                .unwrap_or_default();
            if contre_pentes > 0 {
                ui.colored_label(egui::Color32::YELLOW, format!("{contre_pentes} portions sous le relief : creusement limité à la profondeur du lit. Corrigez la pente ou le tracé pour dégager l’eau."));
            }
            let mut retirer = None;
            let mut changement = None;
            for (k, c) in r.cascades.iter().enumerate() {
                ui.collapsing(format!("Cascade {} · A / B", k + 1), |ui| {
                    let mut nouveau = *c;
                    if let Some(v) = reglage(
                        ui,
                        egui::Id::new(("cascade_a", id, k)),
                        c.distance_m,
                        0.0..=(longueur - 1.0).max(0.0),
                        " m · A depuis la source",
                        0.1,
                    ) {
                        nouveau.distance_m = v;
                        nouveau.fin_m = c.fin_m.map(|b| (b + v - c.distance_m).min(longueur));
                    }
                    let b = c.fin_m.unwrap_or((c.distance_m + 2.0).min(longueur));
                    if let Some(v) = reglage(
                        ui,
                        egui::Id::new(("cascade_b", id, k)),
                        b,
                        (c.distance_m + 0.1)..=longueur.max(c.distance_m + 0.1),
                        " m · B depuis la source",
                        0.1,
                    ) {
                        nouveau.fin_m = Some(v);
                    }
                    let haut = c.niveau_amont_m.unwrap_or(niveaux.get(k).copied().unwrap_or(0.0));
                    let bas = haut - c.hauteur_m;
                    if let Some(v) = reglage(
                        ui,
                        egui::Id::new(("cascade_ha", id, k)),
                        haut,
                        projet.carte.manifeste.altitude_min_m..=projet.carte.manifeste.altitude_max_m,
                        " m · altitude A",
                        0.1,
                    ) {
                        nouveau.niveau_amont_m = Some(v);
                        nouveau.hauteur_m = (v - bas).max(0.2);
                        nouveau.fin_m = Some(b.max(nouveau.distance_m + 0.1));
                    }
                    if let Some(v) = reglage(
                        ui,
                        egui::Id::new(("cascade_hb", id, k)),
                        bas,
                        projet.carte.manifeste.altitude_min_m..=(haut - 0.2),
                        " m · altitude B",
                        0.1,
                    ) {
                        nouveau.niveau_amont_m = Some(haut);
                        nouveau.hauteur_m = haut - v;
                        nouveau.fin_m = Some(b.max(nouveau.distance_m + 0.1));
                    }
                    if ui.button("Caler A et B sur le terrain").clicked() {
                        let axe = r.axe();
                        if let (Some(a), Some(pied)) = (
                            mcf_geo::point_a(&axe, nouveau.distance_m),
                            mcf_geo::point_a(&axe, b),
                        ) {
                            let ha = projet.carte.relief.hauteur(a);
                            let hb = projet.carte.relief.hauteur(pied);
                            nouveau.niveau_amont_m = Some(ha);
                            nouveau.hauteur_m = (ha - hb).max(0.2);
                            nouveau.fin_m = Some(b.max(nouveau.distance_m + 0.1));
                        }
                    }
                    if ui.button("Retirer cette cascade").clicked() {
                        retirer = Some(k);
                    }
                    if nouveau != *c {
                        changement = Some((k, nouveau));
                    }
                });
            }
            if let Some(k) = retirer {
                let res = projet.carte.modifier("Retirer une cascade", |tx| {
                    tx.paysage()
                        .rivieres
                        .get_mut(&id)
                        .ok_or("rivière introuvable")?
                        .cascades
                        .remove(k);
                    Ok(())
                });
                projet.resultat(res, |()| "Cascade retirée.".into());
            } else if let Some((k, cascade)) = changement {
                let res = projet.carte.modifier("Régler les points de la cascade", |tx| {
                    tx.paysage()
                        .rivieres
                        .get_mut(&id)
                        .ok_or("rivière introuvable")?
                        .cascades[k] = cascade;
                    Ok(())
                });
                projet.resultat(res, |()| {
                    "Position et altitudes de la cascade mises à jour.".into()
                });
            }
            ui.label(
                egui::RichText::new("Outil « 💧 Cascade » : cliquer sur la rivière pour en poser une.")
                    .small()
                    .weak(),
            );
            if ui.button("Inverser le sens (source ↔ embouchure)").clicked() {
                let res = projet.carte.modifier("Inverser une rivière", |tx| {
                    let x = tx.paysage().rivieres.get_mut(&id).ok_or("rivière introuvable")?;
                    x.points.reverse();
                    x.cascades.clear();
                    Ok(())
                });
                projet.resultat(res, |()| "Sens inversé (cascades posées retirées).".into());
            }
            if ui.button("Supprimer la rivière").clicked() {
                outils::supprimer(projet, edition);
            }
        }
        Selection::Grotte(id) => {
            let Some(g) = projet.carte.paysage.grottes.get(&id).cloned() else {
                return;
            };
            titre_inspecteur(ui, g.genre.nom());
            let mut genre = g.genre;
            egui::ComboBox::from_id_salt("genre_souterrain_insp")
                .selected_text(genre.nom())
                .show_ui(ui, |ui| {
                    for x in mcf_carte::paysage::GenreSouterrain::TOUS {
                        ui.selectable_value(&mut genre, x, x.nom());
                    }
                });
            if genre != g.genre {
                let res = projet.carte.modifier("Changer le genre d'un souterrain", |tx| {
                    tx.paysage()
                        .grottes
                        .get_mut(&id)
                        .ok_or("ouvrage introuvable")?
                        .genre = genre;
                    Ok(())
                });
                projet.resultat(res, |()| "Genre changé.".into());
            }
            if let Some(nom) = nom_paysage(ui, edition, id, &g.nom) {
                let res = projet.carte.modifier("Renommer une grotte", |tx| {
                    tx.paysage().grottes.get_mut(&id).ok_or("grotte introuvable")?.nom =
                        nom.trim().to_owned();
                    Ok(())
                });
                projet.resultat(res, |()| "Grotte renommée.".into());
            }
            let (mut largeur, mut hauteur, mut sols) = (None, None, Vec::new());
            let terrain: Vec<f64> = {
                let t = &projet.carte.derive().terrain;
                g.points.iter().map(|p| t.hauteur(*p)).collect()
            };
            egui::Grid::new("grotte").num_columns(2).show(ui, |ui| {
                ui.label("Largeur");
                largeur = reglage(ui, egui::Id::new(("gl", id)), g.largeur_m, 2.0..=60.0, " m", 0.1);
                ui.end_row();
                ui.label("Hauteur");
                hauteur = reglage(ui, egui::Id::new(("gh", id)), g.hauteur_m, 2.0..=40.0, " m", 0.1);
                ui.end_row();
                for (k, s) in g.sols.iter().enumerate() {
                    let nom = if k == 0 {
                        "Sol à l'entrée".to_string()
                    } else {
                        format!("Sol, point {}", k + 1)
                    };
                    ui.label(nom).on_hover_text(format!(
                        "Terrain au-dessus : {:.1} m (roche au-dessus de la voûte : {:.1} m).",
                        terrain[k],
                        terrain[k] - s - g.hauteur_m
                    ));
                    if let Some(v) =
                        reglage(ui, egui::Id::new(("gs", id, k)), *s, -1000.0..=10000.0, " m", 0.1)
                    {
                        sols.push((k, v));
                    }
                    ui.end_row();
                }
            });
            if largeur.is_some() || hauteur.is_some() || !sols.is_empty() {
                let res = projet.carte.modifier("Régler une grotte", |tx| {
                    let x = tx.paysage().grottes.get_mut(&id).ok_or("grotte introuvable")?;
                    x.largeur_m = largeur.unwrap_or(x.largeur_m);
                    x.hauteur_m = hauteur.unwrap_or(x.hauteur_m);
                    for (k, v) in &sols {
                        if let Some(s) = x.sols.get_mut(*k) {
                            *s = *v;
                        }
                    }
                    Ok(())
                });
                projet.resultat(res, |()| "Grotte réglée.".into());
            }
            if ui
                .button("Sortie au dernier point")
                .on_hover_text(
                    "Le sol du dernier point est remonté au terrain : la grotte ressort à l'air libre.",
                )
                .clicked()
            {
                let res = projet.carte.modifier("Sortie de grotte", |tx| {
                    let x = tx.paysage().grottes.get_mut(&id).ok_or("grotte introuvable")?;
                    if let (Some(s), Some(t)) = (x.sols.last_mut(), terrain.last()) {
                        *s = *t;
                    }
                    Ok(())
                });
                projet.resultat(res, |()| "La grotte ressort au dernier point.".into());
            }
            if ui.button("Supprimer l'ouvrage").clicked() {
                outils::supprimer(projet, edition);
            }
        }
        _ => {}
    }
}

fn gestion_routes(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    edition: &mut Edition,
    calques: &super::calques::Calques,
) {
    let routes = &projet.carte.reseau.troncons;
    let total = routes.len();
    if total == 0 {
        return;
    }
    let verrouilles = routes.values().filter(|t| t.verrou).count();
    let selection = match edition.selection {
        Selection::Troncon(id) if routes.get(&id).is_some_and(|t| !t.verrou) => Some(id),
        _ => None,
    };
    theme::titre_section(ui, "Tracés de route", None);
    ui.weak(format!("{verrouilles} / {total} tronçons verrouillés"));
    if !calques.selectionnable(super::calques::Categorie::Routes, None) {
        ui.weak("Affichez et déverrouillez le calque Routes pour agir sur les tracés.");
        return;
    }
    ui.add_enabled_ui(edition.glisse.is_none() && edition.points.is_empty(), |ui| {
        ui.horizontal_wrapped(|ui| {
            for (verrou, libelle, n) in [
                (true, "Tout verrouiller", total - verrouilles),
                (false, "Tout déverrouiller", verrouilles),
            ] {
                if ui
                    .add_enabled(n > 0, egui::Button::new(libelle))
                    .on_hover_text("Toutes les routes de la carte. Ctrl+Z annule l’ensemble.")
                    .clicked()
                {
                    let r = projet.carte.verrouiller_routes(verrou);
                    projet.resultat(r, |n| format!("{libelle} · {n} tronçon(s) modifié(s)."));
                }
            }
        });
        let mut demande = None;
        if let Some(id) = selection
            && ui
                .button("Fusionner la chaîne sélectionnée")
                .on_hover_text("Fusionne des deux côtés, jusqu’au carrefour ou changement de réglage.")
                .clicked()
        {
            demande = Some(Some(id));
        }
        if ui
            .add_enabled(
                total - verrouilles >= 2,
                egui::Button::new("Fusionner les tronçons compatibles"),
            )
            .on_hover_text("Toute la carte, hors verrous, carrefours et priorités. Ctrl+Z annule.")
            .clicked()
        {
            demande = Some(None);
        }
        if let Some(depart) = demande {
            match projet.carte.fusionner_troncons(depart) {
                Ok((0, _)) => projet.info("Aucune jonction compatible sur les routes déverrouillées."),
                Ok((n, garde)) => {
                    if let Some(id) = garde {
                        edition.selection = Selection::Troncon(id);
                    }
                    outils::nettoyer_selection(projet, edition);
                    projet.info(format!(
                        "Jonctions converties en points de tracé · {n}. Ctrl+Z pour annuler."
                    ));
                }
                Err(e) => projet.echec(e),
            }
        }
    });
}

fn etape_reseau(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    edition: &mut Edition,
    calques: &super::calques::Calques,
) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(edition.outil == Outil::Tracer, "✏ Tracer")
            .clicked()
        {
            edition.outil = Outil::Tracer;
        }
        if ui
            .selectable_label(edition.outil == Outil::Selection, "⬉ Éditer / sélectionner")
            .clicked()
        {
            edition.outil = Outil::Selection;
            edition.points.clear();
        }
    });
    if ui
        .selectable_label(edition.outil == Outil::LigneElectrique, "⚡ Réseau électrique")
        .on_hover_text("Une ligne sur la carte (Plan et 3D), rien n'est généré ni creusé.")
        .clicked()
    {
        edition.outil = Outil::LigneElectrique;
        edition.points.clear();
    }
    if ui
        .selectable_label(
            edition.outil == Outil::Grotte,
            "🚇 Souterrain (tunnel, égout, métro…)",
        )
        .on_hover_text("Un ouvrage sous le terrain : tracé par clics, double-clic ou Entrée pour finir.")
        .clicked()
    {
        edition.outil = Outil::Grotte;
        edition.points.clear();
        if edition.genre_souterrain == mcf_carte::paysage::GenreSouterrain::Grotte {
            edition.genre_souterrain = mcf_carte::paysage::GenreSouterrain::Tunnel;
            (edition.largeur_grotte, edition.hauteur_grotte) = edition.genre_souterrain.section_defaut();
        }
    }
    if edition.outil == Outil::Grotte {
        souterrain_reglages(ui, edition);
    }
    if edition.outil == Outil::LigneElectrique && !edition.points.is_empty() {
        ui.label(format!(
            "Ligne électrique : {} point(s) posé(s).",
            edition.points.len()
        ));
    }
    if matches!(edition.outil, Outil::Tracer | Outil::Selection) {
        gestion_routes(ui, projet, edition, calques);
    }
    theme::titre_section(ui, "Classe de route", None);
    let profils = projet.carte.manifeste.profils;
    for c in ClasseRoute::TOUTES {
        ui.horizontal_wrapped(|ui| {
            pastille(ui, profils.get(c).couleur_plan);
            if ui
                .selectable_label(
                    edition.classe == c,
                    format!("{} — {} m", c.nom(), profils.get(c).emprise_m()),
                )
                .clicked()
            {
                edition.classe = c;
                edition.outil = Outil::Tracer;
            }
        });
    }
    ui.checkbox(&mut edition.accroche, "Accroche aux routes (2 m)");
    if edition.outil == Outil::Tracer && !edition.points.is_empty() {
        ui.label(format!("{} point(s) posé(s).", edition.points.len()));
    }
    aide(
        ui,
        &[
            "Clics : points du tracé (virages arrondis automatiquement).",
            "Double-clic ou Entrée : terminer. Retour arrière : retirer le dernier point. Échap : abandonner.",
            "Croiser ou toucher une route crée le carrefour. Alt : sans accroche.",
            "Éditer : cliquez une route, glissez ses poignées. Ctrl+clic sur la route : ajouter un point ; Ctrl+clic sur un point : le retirer. Suppr : supprimer le tronçon.",
            "Réseau électrique : clics, puis double-clic ou Entrée. Il ne crée ni carrefour ni terrassement.",
            "Maj+clic (depuis n'importe quel outil) : sélectionner ; l'éditeur ouvre la bonne étape.",
            "² : outil de sélection. F1 Plan, F2 3D, F3 les deux.",
        ],
    );
}

fn etape_quartiers(ui: &mut egui::Ui, edition: &mut Edition) {
    ui.horizontal_wrapped(|ui| {
        for (o, nom) in [
            (Outil::Affecter, "Affecter un îlot"),
            (Outil::ZoneLibre, "Zone libre"),
            (Outil::Selection, "Sélection"),
        ] {
            if ui.selectable_label(edition.outil == o, nom).clicked() {
                edition.outil = o;
                edition.points.clear();
            }
        }
    });
    familles(ui, edition);
    aide(
        ui,
        &[
            "Affecter : cliquez dans un îlot fermé par des routes.",
            "Zone libre : clics, puis Entrée (port, industrie, champs…).",
            "Modifier une zone libre : sélectionnez-la, glissez ses sommets ; Ctrl+clic sur un bord : ajouter un \
             sommet ; Ctrl+clic sur un sommet : le retirer. Un îlot affecté suit ses routes : modifiez les routes.",
            "Étape 5 pour faire pousser le bâti.",
        ],
    );
}

fn familles(ui: &mut egui::Ui, edition: &mut Edition) {
    theme::titre_section(ui, "Famille", None);
    for f in Famille::TOUTES {
        ui.horizontal_wrapped(|ui| {
            pastille(ui, f.couleur_plan());
            if ui.selectable_label(edition.famille == f, f.nom()).clicked() {
                edition.famille = f;
            }
        });
    }
    theme::titre_section(ui, "Densité", None);
    ui.horizontal_wrapped(|ui| {
        for d in Densite::TOUTES {
            if ui.selectable_label(edition.densite == d, d.nom()).clicked() {
                edition.densite = d;
            }
        }
    });
}

fn etape_bati(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    edition: &mut Edition,
    catalogue: &Catalogue,
    biblio: &super::bibliotheque::Catalogue,
    etat_biblio: &mut super::bibliotheque::Etat,
) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(edition.outil == Outil::Lotir, "Lotir un quartier")
            .clicked()
        {
            edition.outil = Outil::Lotir;
        }
        if ui
            .selectable_label(edition.outil == Outil::Selection, "⬉ Ajuster")
            .clicked()
        {
            edition.outil = Outil::Selection;
        }
    });
    if ui.button("Lotir tous les quartiers").clicked() {
        let r = projet.carte.lotir_tout();
        projet.resultat(r, |n| {
            format!("{n} bâtiment(s) ont poussé (les bâtiments manuels n'ont pas bougé).")
        });
    }
    if !edition.conflits.is_empty() {
        ui.label(
            egui::RichText::new(format!(
                "⚠ {} bâtiment(s) empiètent sur une route (contour rouge).",
                edition.conflits.len()
            ))
            .color(egui::Color32::from_rgb(230, 80, 70)),
        );
    }
    aide(
        ui,
        &[
            "Lotir : cliquez un quartier (façades sur les bords, rangées et allées à l'intérieur) ; relancer ne \
             touche que les blocs « générés ».",
            "Ajuster : cliquez un bâtiment (Plan ou 3D, même avec « Lotir »), glissez-le (il devient « manuel »). \
             Ctrl+clic : sélection multiple. Glisser depuis un endroit vide : rectangle de sélection (Ctrl : \
             ajouter).",
            "Gizmo : flèche rouge = axe X, bleue = axe Z, carré = libre, anneau vert = tourner (crans de 5°, Alt : \
             libre ; Maj : mouvement fin). R / Maj+R : tourner de 90°. G : afficher / masquer le gizmo (aussi sur les \
             objets de décor).",
            "Suppr : supprimer. Verrou, position, cap et niveaux dans l'inspecteur.",
        ],
    );
    ui.separator();
    pose(ui, edition, catalogue, biblio, etat_biblio);
}

/// Pose depuis la bibliothèque : bâtiments et décor se choisissent dans la fenêtre 📚 (B) ; ici, ce qui est en
/// main et son cap.
fn pose(
    ui: &mut egui::Ui,
    edition: &mut Edition,
    catalogue: &Catalogue,
    biblio: &super::bibliotheque::Catalogue,
    etat_biblio: &mut super::bibliotheque::Etat,
) {
    theme::titre_section(ui, "Poser depuis la bibliothèque", None);
    ui.horizontal_wrapped(|ui| {
        if ui
            .button("🏠 Bâtiments…")
            .on_hover_text("Ouvre la bibliothèque sur les bâtiments.")
            .clicked()
        {
            etat_biblio.ouvrir_sur("batiments");
        }
        if ui
            .button(format!("{}  Décor…", crate::icones::OBJET))
            .on_hover_text("Ouvre la bibliothèque : mobilier urbain, arbres, signalisation, barrières…")
            .clicked()
        {
            etat_biblio.ouvrir_sur("mobilier");
        }
    });
    if let Some(e) = &catalogue.erreur {
        ui.label(
            egui::RichText::new(format!("⚠ Catalogue des bâtiments refusé : {e}"))
                .color(egui::Color32::from_rgb(230, 80, 70)),
        );
    }
    let en_main = match edition.outil {
        Outil::Poser(i) => catalogue.fiches.get(i).map(|f| {
            format!(
                "🏠 {} · {:.0} × {:.0} m, {:.0} m de haut",
                f.nom, f.largeur_m, f.profondeur_m, f.hauteur_m
            )
        }),
        Outil::PoserObjet(place) | Outil::PoserLigne(place) => biblio
            .biblio
            .as_ref()
            .and_then(|b| b.objet(place))
            .map(|o| format!("{}  {}", crate::icones::OBJET, o.nom)),
        _ => None,
    };
    match en_main {
        Some(nom) => {
            ui.label(egui::RichText::new(format!("En main : {nom}")).strong());
            if matches!(edition.outil, Outil::PoserLigne(_)) {
                ui.label("Tracez un segment, puis validez dans le panneau « Pose en ligne ».");
                return;
            }
            ui.horizontal(|ui| {
                ui.add(
                    egui::DragValue::new(&mut edition.cap_pose)
                        .range(0.0..=359.9)
                        .speed(1.0)
                        .suffix("°")
                        .prefix("cap : "),
                );
                if ui.button("Fini (Échap)").clicked() {
                    edition.outil = Outil::Selection;
                }
            });
            ui.label(egui::RichText::new("Clic : poser · R : +90° · Maj+R : −90°").weak());
        }
        None => {
            ui.label(
                egui::RichText::new(
                    "Choisissez un objet dans la bibliothèque, puis « ✋ Poser » (ou double-clic sur sa vignette).",
                )
                .weak(),
            );
        }
    }
}

fn etape_export(ui: &mut egui::Ui, projet: &mut Projet, edition: &mut Edition) {
    theme::titre_section(ui, "Publier sur le jeu", None);
    super::publication::panneau(ui, projet, edition);
    ui.separator();
    theme::titre_section(ui, "Aperçu (PNG, ≤ 2048 px)", None);
    ui.horizontal_wrapped(|ui| {
        for (s, nom) in [(StylePlan::Complet, "Plan stylisé"), (StylePlan::Jeu, "Minimap")] {
            if ui.button(nom).clicked() {
                let r = export::exporter_apercu(&mut projet.carte, s);
                projet.resultat_succes("Aperçu exporté", r, |p| {
                    format!("Aperçu écrit : {}", p.display())
                });
            }
        }
    });
    ui.separator();
    theme::titre_section(ui, "Exports complets", None);
    ui.checkbox(&mut edition.ecraser_export, "Remplacer un export existant");
    if ui.button("Plan en tuiles (0,5 m/px)").clicked() {
        let r = export::exporter(&mut projet.carte, 0.5, StylePlan::Complet, edition.ecraser_export);
        projet.resultat_succes("Plan exporté", r, |v| {
            format!("{} tuile(s) exportée(s).", v.len())
        });
    }
    if ui.button("Pyramide minimap / GPS").clicked() {
        let r = export::exporter(&mut projet.carte, 0.5, StylePlan::Jeu, edition.ecraser_export);
        projet.resultat_succes("Minimap exportée", r, |v| {
            format!("{} tuile(s) de minimap exportée(s).", v.len())
        });
    }
    ui.separator();
    theme::titre_section(ui, "Graphe routier (GPS, IA)", None);
    // Résumé du graphe recalculé seulement quand le réseau change (pas à chaque image).
    let rev = projet.carte.revisions.reseau;
    let resume = ui
        .ctx()
        .memory_mut(|m| m.data.get_temp::<(u64, String)>(egui::Id::new("graphe_routier")));
    let texte = match resume {
        Some((r, t)) if r == rev => t,
        _ => {
            let g = GrapheRoutier::construire(&projet.carte.reseau, &projet.carte.manifeste.profils);
            let t = format!(
                "{} nœud(s), {} arête(s), {} composante(s){}",
                g.noeuds.len(),
                g.aretes.len(),
                g.composantes(),
                if g.connexe() { " — tout est relié" } else { "" }
            );
            ui.ctx().memory_mut(|m| {
                m.data
                    .insert_temp(egui::Id::new("graphe_routier"), (rev, t.clone()))
            });
            t
        }
    };
    ui.label(texte);
    aide(
        ui,
        &["Les exports exigent une carte enregistrée ; ils vont dans <projet>/exports/."],
    );
}

fn inspecteur(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    edition: &mut Edition,
    catalogue: &Catalogue,
    biblio: &super::bibliotheque::Catalogue,
    pack: &super::marqueurs::CatalogueMarqueurs,
) {
    match edition.selection.clone() {
        Selection::Marqueur(_) | Selection::Riviere(_) | Selection::Grotte(_) => {
            inspecteur_paysage(ui, projet, edition, pack);
        }
        Selection::Objets(ids) => objets(ui, projet, edition, biblio, &ids),
        Selection::Plante(visee) => {
            titre_inspecteur(ui, format!("Plante · {}", visee.plante.modele));
            let [x, z] = visee.plante.position_m();
            ui.label(format!("Position : {x:.2} ; {z:.2} m"));
            ui.label(match visee.cible {
                mcf_vegetation::CiblePlante::Tiree(_) => "Tirée par un biome.",
                mcf_vegetation::CiblePlante::Posee(_) => "Déplacée à la main.",
            });
            ui.label("Gizmo : déplacer et tourner. Suppr : retirer la plante.");
        }
        Selection::Rien => {
            theme::etat_vide(
                ui,
                crate::icones::SELECTION,
                "Rien de sélectionné",
                "Cliquez un élément de la carte, ou glissez depuis le vide pour en prendre plusieurs.",
            );
        }
        Selection::Batiments(ids) if ids.len() == 1 => {
            let id = ids[0];
            let Some(b) = projet.carte.batiments.get(&id).cloned() else {
                return;
            };
            let fiche = b.modele.as_ref().map(|m| {
                catalogue
                    .fiche(&m.fiche)
                    .map_or_else(|| format!("{} (fiche absente)", m.fiche), |f| f.nom.clone())
            });
            match &fiche {
                Some(nom) => titre_inspecteur(ui, format!("{nom} · {}", b.famille.nom())),
                None => titre_inspecteur(ui, format!("Bâtiment · {}", b.famille.nom())),
            };
            position_et_cap(ui, projet, id, &b);
            super::enseignes::inspecteur(ui, projet, edition, catalogue, id, &b);
            egui::Grid::new("bat").num_columns(2).show(ui, |ui| {
                ui.label("Origine");
                ui.label(match b.origine {
                    Origine::Genere => "générée",
                    Origine::Manuel => "manuelle",
                });
                ui.end_row();
                ui.label("Emprise au sol");
                ui.label(format!("{:.0} m²", polygone::aire(&b.empreinte)));
                ui.end_row();
                ui.label("Hauteur");
                ui.label(format!("{:.1} m", b.hauteur()));
                ui.end_row();
            });
            let mut niveaux = b.niveaux;
            if b.modele.is_none()
                && ui
                    .add(
                        egui::DragValue::new(&mut niveaux)
                            .range(1..=80)
                            .prefix("niveaux : "),
                    )
                    .changed()
            {
                let r = projet.carte.modifier("Niveaux", |tx| {
                    if let Some(x) = tx.batiment(id) {
                        x.niveaux = niveaux;
                        x.origine = Origine::Manuel;
                    }
                    Ok(())
                });
                projet.resultat(r, |()| format!("{niveaux} niveau(x)."));
            }
            let mut verrou = b.verrou;
            if ui.checkbox(&mut verrou, "Verrouillé").changed() {
                let r = projet.carte.modifier("Verrou", |tx| {
                    if let Some(x) = tx.batiment(id) {
                        x.verrou = verrou;
                    }
                    Ok(())
                });
                projet.resultat(r, |()| {
                    if verrou { "Verrouillé." } else { "Déverrouillé." }.into()
                });
            }
            super::fondations::inspecteur(ui, projet, &[id], catalogue);
            if ui.button("Supprimer").clicked() {
                outils::supprimer(projet, edition);
            }
        }
        Selection::Batiments(ids) => {
            titre_inspecteur(ui, format!("{} bâtiments", ids.len()));
            ui.horizontal_wrapped(|ui| {
                for (v, nom) in [(true, "Verrouiller"), (false, "Déverrouiller")] {
                    if ui.button(nom).clicked() {
                        let r = projet.carte.modifier("Verrou", |tx| {
                            for i in &ids {
                                if let Some(x) = tx.batiment(*i) {
                                    x.verrou = v;
                                }
                            }
                            Ok(())
                        });
                        projet.resultat(r, |()| "Fait.".into());
                    }
                }
            });
            super::fondations::inspecteur(ui, projet, &ids, catalogue);
            if ui.button("Supprimer").clicked() {
                outils::supprimer(projet, edition);
            }
        }
        Selection::Troncon(id) => {
            let Some(mut verrou) = projet.carte.reseau.troncons.get(&id).map(|t| t.verrou) else {
                return;
            };
            if ui.checkbox(&mut verrou, "🔒 Verrouiller la route").changed() {
                let r = projet.carte.modifier("Verrouiller la route", |tx| {
                    tx.reseau()
                        .troncons
                        .get_mut(&id)
                        .ok_or("Route introuvable")?
                        .verrou = verrou;
                    Ok(())
                });
                projet.resultat(r, |()| {
                    if verrou {
                        "Route verrouillée : poignées et aides désactivées.".into()
                    } else {
                        "Route déverrouillée.".into()
                    }
                });
            }
            if verrou {
                ui.label("Route visible et conservée en cache. Déverrouillez pour modifier son tracé.");
                return;
            }
            let Some(t) = projet.carte.reseau.troncons.get(&id).cloned() else {
                return;
            };
            let longueur = projet
                .carte
                .derive()
                .geo
                .troncons
                .get(&id)
                .map(|g| g.longueur)
                .unwrap_or(0.0);
            titre_inspecteur(ui, format!("Tronçon · {}", t.classe.nom()));
            ui.label(format!(
                "{:.1} m, {} point(s) de forme, emprise {} m",
                longueur,
                t.points.len(),
                projet.carte.manifeste.profils.get(t.classe).emprise_m()
            ));
            let mut classe = t.classe;
            egui::ComboBox::from_label("Classe")
                .selected_text(classe.nom())
                .show_ui(ui, |ui| {
                    for c in ClasseRoute::TOUTES {
                        ui.selectable_value(&mut classe, c, c.nom());
                    }
                });
            if classe != t.classe {
                let r = projet
                    .carte
                    .modifier(&format!("Classe : {}", classe.nom()), |tx| {
                        if let Some(x) = tx.reseau().troncons.get_mut(&id) {
                            x.classe = classe;
                        }
                        Ok(())
                    });
                projet.resultat(r, |()| "Classe changée : profil et carrefours recalculés.".into());
            }
            let mut surface = t.surface;
            let mut marquages = t.marquages;
            egui::ComboBox::from_label("Revêtement peint")
                .selected_text(surface.map_or("Selon la classe", mcf_carte::peinture::Surface::nom))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut surface, None, "Selon la classe");
                    for v in mcf_carte::peinture::Surface::TOUTES {
                        ui.selectable_value(&mut surface, Some(v), v.nom());
                    }
                });
            ui.checkbox(&mut marquages, "Marquages au sol");
            ui.label(
                egui::RichText::new(
                    "Le tracé ne modifie pas le relief. Trottoirs et bordures : objets de la bibliothèque.",
                )
                .weak(),
            );
            if surface != t.surface || marquages != t.marquages {
                let r = projet
                    .carte
                    .modifier("Revêtement et marquages de la route", |tx| {
                        if let Some(t) = tx.reseau().troncons.get_mut(&id) {
                            t.surface = surface;
                            t.marquages = marquages;
                        }
                        Ok(())
                    });
                projet.resultat(r, |()| "Dessin de la route mis à jour.".into());
            }
            // Le texte saisi vit dans l'état d'édition (sinon il serait remplacé à chaque image).
            if edition.nom_saisi.as_ref().is_none_or(|(i, _)| *i != id) {
                edition.nom_saisi = Some((id, t.nom.clone().unwrap_or_default()));
            }
            let mut valider = false;
            ui.label("Nom de la voie");
            ui.horizontal_wrapped(|ui| {
                if let Some((_, texte)) = &mut edition.nom_saisi {
                    let rep = ui.add(egui::TextEdit::singleline(texte).desired_width(160.0));
                    valider |= rep.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                }
                valider |= ui.button("Valider").clicked();
            });
            if valider && let Some((_, texte)) = edition.nom_saisi.clone() {
                let valeur = (!texte.trim().is_empty()).then(|| texte.trim().to_owned());
                let ancien = t.nom.clone();
                // Une voie traverse plusieurs carrefours : tous les tronçons qui portaient le même nom suivent.
                let r = projet.carte.modifier("Nommer la voie", |tx| {
                    let mut n = 0;
                    for (i, x) in tx.reseau().troncons.iter_mut() {
                        if *i == id || (ancien.is_some() && x.nom == ancien) {
                            x.nom = valeur.clone();
                            n += 1;
                        }
                    }
                    Ok(n)
                });
                projet.resultat(r, |n| format!("Voie nommée ({n} tronçon(s))."));
            }
            ui.label(
                egui::RichText::new("Glissez les poignées (blanches : carrefours / extrémités).")
                    .small()
                    .weak(),
            );
            if ui.button("Supprimer le tronçon").clicked() {
                outils::supprimer(projet, edition);
            }
        }
        Selection::LigneElectrique(id) => {
            let n = projet
                .carte
                .reseau
                .lignes_electriques
                .get(&id)
                .map_or(0, |l| l.points.len());
            theme::titre_section(ui, "Ligne électrique", None);
            ui.label(format!(
                "{n} point(s). Un trait sur la carte : rien n'est généré."
            ));
            if ui.button("Supprimer la ligne").clicked() {
                outils::supprimer(projet, edition);
            }
        }
        Selection::Quartier(id) => {
            let (famille, densite, libre, nom, genre) =
                if let Some(a) = projet.carte.quartiers.affectations.get(&id) {
                    (a.famille, a.densite, false, a.nom.clone(), String::new())
                } else if let Some(z) = projet.carte.quartiers.zones.get(&id) {
                    (z.famille, z.densite, true, z.nom.clone(), z.genre.clone())
                } else {
                    return;
                };
            titre_inspecteur(ui, if libre { "Zone libre" } else { "Îlot affecté" });
            let (mut f, mut d) = (famille, densite);
            egui::ComboBox::from_label("Famille")
                .selected_text(f.nom())
                .show_ui(ui, |ui| {
                    for x in Famille::TOUTES {
                        ui.selectable_value(&mut f, x, x.nom());
                    }
                });
            egui::ComboBox::from_label("Densité")
                .selected_text(d.nom())
                .show_ui(ui, |ui| {
                    for x in Densite::TOUTES {
                        ui.selectable_value(&mut d, x, x.nom());
                    }
                });
            if (f, d) != (famille, densite) {
                let r = projet.carte.modifier("Changer le quartier", |tx| {
                    let q = tx.quartiers();
                    if let Some(a) = q.affectations.get_mut(&id) {
                        a.famille = f;
                        a.densite = d;
                    } else if let Some(z) = q.zones.get_mut(&id) {
                        z.famille = f;
                        z.densite = d;
                    }
                    Ok(())
                });
                projet.resultat(r, |()| {
                    "Quartier modifié. « Lotir » pour régénérer son bâti.".into()
                });
            }
            // Nom (et type de jeu d'une zone libre) : lus par le jeu (`mcf_monde::Monde::quartier_en`, B-08).
            let saisie = |ui: &mut egui::Ui, etiquette: &str, sel: &str, actuel: &str, max: usize| {
                let cle = egui::Id::new(("saisie_quartier", sel, id));
                let mut texte =
                    ui.data_mut(|d| d.get_temp_mut_or_insert_with(cle, || actuel.to_owned()).clone());
                let r = ui
                    .horizontal(|ui| {
                        ui.label(etiquette);
                        ui.add(egui::TextEdit::singleline(&mut texte).char_limit(max))
                    })
                    .inner;
                if r.lost_focus() {
                    ui.data_mut(|d| d.remove::<String>(cle));
                    (texte.trim() != actuel).then(|| texte.trim().to_owned())
                } else {
                    if r.has_focus() {
                        ui.data_mut(|d| d.insert_temp(cle, texte));
                    } else {
                        ui.data_mut(|d| d.remove::<String>(cle));
                    }
                    None
                }
            };
            if let Some(n) = saisie(ui, "Nom", "nom", &nom, mcf_carte::paysage::MAX_NOM) {
                let r = projet.carte.modifier("Nommer un quartier", |tx| {
                    let q = tx.quartiers();
                    if let Some(a) = q.affectations.get_mut(&id) {
                        a.nom = n;
                    } else if let Some(z) = q.zones.get_mut(&id) {
                        z.nom = n;
                    }
                    Ok(())
                });
                projet.resultat(r, |()| "Quartier nommé.".into());
            }
            if libre {
                if let Some(g) = saisie(ui, "Type de jeu", "type", &genre, mcf_carte::paysage::MAX_TYPE) {
                    let r = projet.carte.modifier("Type d'une zone", |tx| {
                        tx.quartiers().zones.get_mut(&id).ok_or("zone introuvable")?.genre = g;
                        Ok(())
                    });
                    projet.resultat(r, |()| "Type de la zone changé.".into());
                }
                ui.label(
                    egui::RichText::new("Type : minuscules, chiffres, _ ou - (vide : simple quartier).")
                        .small()
                        .weak(),
                );
            }
            let n = projet
                .carte
                .batiments
                .values()
                .filter(|b| b.affectation == Some(id))
                .count();
            ui.label(format!("{n} bâtiment(s) rattaché(s)."));
            ui.horizontal_wrapped(|ui| {
                if ui.button("Lotir").clicked() {
                    let r = projet.carte.lotir(id);
                    projet.resultat(r, |n| format!("{n} bâtiment(s) ont poussé."));
                }
                if ui.button("Retirer").clicked() {
                    outils::supprimer(projet, edition);
                }
            });
        }
    }
}

/// Objets de décor sélectionnés : nom, position, cap, échelle, hauteur, verrou ; une étape d'historique par valeur
/// saisie.
fn objets(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    edition: &mut Edition,
    biblio: &super::bibliotheque::Catalogue,
    ids: &[mcf_carte::Id],
) {
    let premiers: Vec<mcf_carte::ObjetDecor> = ids
        .iter()
        .filter_map(|i| projet.carte.decor.get(i).cloned())
        .collect();
    let Some(o) = premiers.first().cloned() else {
        return;
    };
    let nom = |id: &str| {
        biblio
            .biblio
            .as_ref()
            .and_then(|b| b.chercher_id(id))
            .map_or_else(|| format!("{id} (absent de la bibliothèque)"), |x| x.nom.clone())
    };
    if ids.len() == 1 {
        let id = ids[0];
        titre_inspecteur(ui, nom(&o.modele));
        ui.label(egui::RichText::new(&o.modele).monospace().weak());
        ui.add_enabled_ui(!o.verrou, |ui| {
            let (mut x, mut z) = (o.position[0], o.position[1]);
            ui.horizontal(|ui| {
                let rx = ui.add(
                    egui::DragValue::new(&mut x)
                        .speed(0.05)
                        .min_decimals(2)
                        .max_decimals(3)
                        .prefix("X : ")
                        .suffix(" m"),
                );
                let rz = ui.add(
                    egui::DragValue::new(&mut z)
                        .speed(0.05)
                        .min_decimals(2)
                        .max_decimals(3)
                        .prefix("Z : ")
                        .suffix(" m"),
                );
                if rx.changed() || rz.changed() {
                    let t = Transformation::deplacement([x - o.position[0], z - o.position[1]]);
                    let r = projet.carte.transformer_objets(&[id], &t);
                    projet.resultat(r, |_| format!("Objet en ({x:.2} ; {z:.2})."));
                }
            });
            let mut cap = o.cap_deg;
            let mut deg = 0.0;
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::DragValue::new(&mut cap)
                            .range(0.0..=359.9)
                            .speed(0.5)
                            .fixed_decimals(1)
                            .prefix("cap : ")
                            .suffix("°"),
                    )
                    .changed()
                {
                    deg = cap - o.cap_deg;
                }
                for (texte, d) in [
                    ("⟲ 90°", 90.0),
                    ("⟳ 90°", -90.0),
                    ("⟲ 15°", 15.0),
                    ("⟳ 15°", -15.0),
                ] {
                    if ui.small_button(texte).clicked() {
                        deg = d;
                    }
                }
            });
            if deg != 0.0 {
                let r = projet
                    .carte
                    .transformer_objets(&[id], &Transformation::rotation(deg, o.position));
                projet.resultat(r, |_| format!("Tourné de {deg:.1}°."));
            }
            let mut dy = o.decalage_y_m;
            if ui
                .add(
                    egui::DragValue::new(&mut dy)
                        .range(-mcf_carte::decor::DECALAGE_Y_MAX_M..=mcf_carte::decor::DECALAGE_Y_MAX_M)
                        .speed(0.02)
                        .min_decimals(2)
                        .max_decimals(3)
                        .prefix("hauteur : ")
                        .suffix(" m"),
                )
                .changed()
            {
                let t = Transformation {
                    dy_m: dy - o.decalage_y_m,
                    ..Default::default()
                };
                let r = projet.carte.transformer_objets(&[id], &t);
                projet.resultat(r, |_| format!("Hauteur : {dy:+.2} m."));
            }
            // Inclinaison (aussi aux anneaux rouge et bleu du gizmo, en 3D).
            let borne = mcf_carte::decor::INCLINAISON_MAX_DEG;
            let (mut tg, mut rl) = (o.tangage_deg, o.roulis_deg);
            ui.horizontal(|ui| {
                let a = ui.add(
                    egui::DragValue::new(&mut tg)
                        .range(-borne..=borne)
                        .speed(0.25)
                        .fixed_decimals(1)
                        .prefix("tangage : ")
                        .suffix("°"),
                );
                let r = ui.add(
                    egui::DragValue::new(&mut rl)
                        .range(-borne..=borne)
                        .speed(0.25)
                        .fixed_decimals(1)
                        .prefix("roulis : ")
                        .suffix("°"),
                );
                let remettre = (o.tangage_deg != 0.0 || o.roulis_deg != 0.0)
                    && ui
                        .small_button("droit")
                        .on_hover_text("Remettre l'objet droit")
                        .clicked();
                if remettre {
                    (tg, rl) = (0.0, 0.0);
                }
                if a.changed() || r.changed() || remettre {
                    let t = Transformation {
                        tangage_deg: tg - o.tangage_deg,
                        roulis_deg: rl - o.roulis_deg,
                        ..Default::default()
                    };
                    let r = projet.carte.transformer_objets(&[id], &t);
                    projet.resultat(r, |_| format!("Inclinaison : tangage {tg:.1}°, roulis {rl:.1}°."));
                }
            });
        });
    } else {
        titre_inspecteur(ui, format!("{} objets", ids.len()));
    }
    niveau_objets(ui, projet, ids, &premiers);
    let mut echelle = o.echelle;
    let (min, max) = mcf_carte::decor::ECHELLE;
    if ui
        .add(
            egui::DragValue::new(&mut echelle)
                .range(min..=max)
                .speed(0.01)
                .fixed_decimals(2)
                .prefix("échelle : ×"),
        )
        .changed()
    {
        let r = projet.carte.mettre_a_l_echelle(ids, echelle);
        projet.resultat(r, |n| format!("{n} objet(s) à l'échelle ×{echelle:.2}."));
    }
    ui.horizontal_wrapped(|ui| {
        let verrou = premiers.iter().all(|x| x.verrou);
        let mut v = verrou;
        if ui.checkbox(&mut v, "Verrouillé").changed() {
            let r = projet.carte.verrouiller_objets(ids, v);
            projet.resultat(r, |_| if v { "Verrouillé." } else { "Déverrouillé." }.into());
        }
        if ui.button("Supprimer (Suppr)").clicked() {
            outils::supprimer(projet, edition);
        }
    });
    ui.label(
        egui::RichText::new("Glisser : déplacer · R / Maj+R : tourner · Ctrl+clic : ajouter à la sélection")
            .weak(),
    );
}

/// Mise à niveau des objets sélectionnés : même altitude absolue pour tous (dalles d'une terrasse sur une pente).
/// L'altitude proposée est celle du premier objet ; « Mettre à niveau » l'applique à tous (une étape d'historique).
fn niveau_objets(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    ids: &[mcf_carte::Id],
    objets: &[mcf_carte::ObjetDecor],
) {
    let Some(premier) = objets.first() else {
        return;
    };
    let terrain = &projet.carte.derive().terrain;
    let altitudes: Vec<f64> = objets
        .iter()
        .map(|o| terrain.hauteur(o.position) + o.decalage_y_m)
        .collect();
    let (min, max) = altitudes
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), h| {
            (a.min(*h), b.max(*h))
        });
    let actuelle = terrain.hauteur(premier.position) + premier.decalage_y_m;
    // Saisie gardée d'une image à l'autre tant que la sélection ne change pas.
    let cle = egui::Id::new(("niveau_objets", ids.first().copied(), ids.len()));
    let mut cible: f64 = ui.data_mut(|d| *d.get_temp_mut_or(cle, actuelle));
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut cible)
                .speed(0.005)
                .min_decimals(2)
                .max_decimals(3)
                .prefix("altitude : ")
                .suffix(" m"),
        )
        .on_hover_text("Altitude absolue visée (m) : chaque objet est monté ou descendu pour l'atteindre.");
        let tous = ids.len() > 1;
        let texte = if tous { "Mettre à niveau" } else { "Appliquer" };
        if ui
            .button(texte)
            .on_hover_text("Met tous les objets sélectionnés à cette altitude, quel que soit le terrain sous eux.")
            .clicked()
        {
            let r = projet.carte.niveler_objets(ids, cible);
            match r {
                Ok((n, 0)) => projet.info(format!("{n} objet(s) à {cible:.3} m.")),
                Ok((n, b)) => projet.attention(format!(
                    "{n} objet(s) mis à niveau, dont {b} bornés à ± {} m du terrain : ils n'atteignent pas {cible:.3} m.",
                    mcf_carte::decor::DECALAGE_Y_MAX_M
                )),
                Err(e) => projet.echec(e),
            }
        }
        if ui
            .small_button("↺")
            .on_hover_text("Reprendre l'altitude du premier objet")
            .clicked()
        {
            cible = actuelle;
        }
    });
    ui.data_mut(|d| d.insert_temp(cle, cible));
    if ids.len() > 1 {
        let ecart = max - min;
        let texte = if ecart < 0.0005 {
            "Tous à la même altitude.".to_string()
        } else {
            format!(
                "Altitudes de {min:.3} à {max:.3} m (écart {:.1} cm).",
                ecart * 100.0
            )
        };
        ui.label(egui::RichText::new(texte).weak());
    }
}

/// Position du centre et orientation, au clavier : une étape d'historique par valeur saisie.
fn position_et_cap(ui: &mut egui::Ui, projet: &mut Projet, id: mcf_carte::Id, b: &mcf_carte::Batiment) {
    let c = b.centre();
    let (mut x, mut z) = (c[0], c[1]);
    // Bloc : pas de cap stocké, on applique une rotation relative.
    let cap = b.modele.as_ref().map(|m| m.cap_deg);
    let mut cap_saisi = cap.unwrap_or(0.0);
    let mut deg = 0.0;
    ui.add_enabled_ui(!b.verrou, |ui| {
        ui.horizontal(|ui| {
            let rx = ui.add(
                egui::DragValue::new(&mut x)
                    .speed(0.1)
                    .min_decimals(2)
                    .max_decimals(3)
                    .prefix("X : ")
                    .suffix(" m"),
            );
            let rz = ui.add(
                egui::DragValue::new(&mut z)
                    .speed(0.1)
                    .min_decimals(2)
                    .max_decimals(3)
                    .prefix("Z : ")
                    .suffix(" m"),
            );
            if rx.changed() || rz.changed() {
                let r = projet
                    .carte
                    .transformer_batiments(&[id], &Transformation::deplacement([x - c[0], z - c[1]]));
                projet.resultat(r, |_| format!("Centre en ({x:.2} ; {z:.2})."));
            }
        });
        ui.horizontal(|ui| {
            if let Some(avant) = cap {
                if ui
                    .add(
                        egui::DragValue::new(&mut cap_saisi)
                            .range(0.0..=359.9)
                            .speed(0.5)
                            .fixed_decimals(1)
                            .prefix("cap : ")
                            .suffix("°"),
                    )
                    .changed()
                {
                    deg = cap_saisi - avant;
                }
            } else {
                ui.label("tourner :");
            }
            for (texte, d) in [
                ("⟲ 90°", 90.0),
                ("⟳ 90°", -90.0),
                ("⟲ 15°", 15.0),
                ("⟳ 15°", -15.0),
            ] {
                if ui.small_button(texte).clicked() {
                    deg = d;
                }
            }
        });
    });
    if deg != 0.0 {
        let r = projet
            .carte
            .transformer_batiments(&[id], &Transformation::rotation(deg, c));
        projet.resultat(r, |_| format!("Tourné de {deg:.1}°."));
    }
    // Hauteur et inclinaison : valeurs absolues saisies, appliquées en écart.
    let mut t = Transformation::default();
    let mut dy = b.decalage_y_m;
    ui.add_enabled_ui(!b.verrou, |ui| {
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::DragValue::new(&mut dy)
                        .range(
                            -mcf_carte::batiments::DECALAGE_Y_MAX_M..=mcf_carte::batiments::DECALAGE_Y_MAX_M,
                        )
                        .speed(0.05)
                        .fixed_decimals(2)
                        .prefix("Y : ")
                        .suffix(" m"),
                )
                .on_hover_text(
                    "Hauteur par rapport au sol sous le centre (+ : socle, − : enfoncé dans la pente)",
                )
                .changed()
            {
                t.dy_m = dy - b.decalage_y_m;
            }
        });
        if let Some(m) = &b.modele {
            let borne = mcf_carte::batiments::INCLINAISON_MAX_DEG;
            let (mut tg, mut rl) = (m.tangage_deg, m.roulis_deg);
            ui.horizontal(|ui| {
                let a = ui.add(
                    egui::DragValue::new(&mut tg)
                        .range(-borne..=borne)
                        .speed(0.25)
                        .fixed_decimals(1)
                        .prefix("tangage : ")
                        .suffix("°"),
                );
                let r = ui.add(
                    egui::DragValue::new(&mut rl)
                        .range(-borne..=borne)
                        .speed(0.25)
                        .fixed_decimals(1)
                        .prefix("roulis : ")
                        .suffix("°"),
                );
                if a.changed() || r.changed() {
                    t.tangage_deg = tg - m.tangage_deg;
                    t.roulis_deg = rl - m.roulis_deg;
                }
            });
        }
    });
    if !t.est_nulle() {
        let r = projet.carte.transformer_batiments(&[id], &t);
        projet.resultat(r, |_| "Hauteur / inclinaison modifiées.".into());
    }
}

fn statistiques(ui: &mut egui::Ui, projet: &mut Projet) {
    let c = &projet.carte;
    // Un seul passage sur les tronçons (demander le degré de chaque nœud reparcourait tout le réseau : 7 848 nœuds ×
    // 4 100 tronçons à chaque image).
    let mut degres: std::collections::HashMap<mcf_carte::Id, u32> = std::collections::HashMap::new();
    for t in c.reseau.troncons.values() {
        *degres.entry(t.de).or_default() += 1;
        *degres.entry(t.vers).or_default() += 1;
    }
    let carrefours = degres.values().filter(|d| **d >= 3).count();
    let (troncons, batiments) = (c.reseau.troncons.len(), c.batiments.len());
    let quartiers = c.quartiers.affectations.len() + c.quartiers.zones.len();
    let ilots = projet.carte.derive().ilots.len();
    egui::Grid::new("stats").num_columns(2).show(ui, |ui| {
        for (k, v) in [
            ("Tronçons", troncons),
            ("Carrefours", carrefours),
            ("Îlots", ilots),
            ("Quartiers", quartiers),
            ("Bâtiments", batiments),
        ] {
            ui.label(k);
            ui.label(v.to_string());
            ui.end_row();
        }
    });
}

/// Importe un PNG comme calque de référence (validation stricte dans `mcf_carte`) et ouvre l'étape où on le règle.
fn importer_image(projet: &mut Projet, edition: &mut Edition, chemin: &Path) {
    edition.chemin_image = chemin.display().to_string();
    match projet.carte.importer_reference_fichier(chemin) {
        Ok(id) => {
            if edition.etape != Etape::Cadre {
                edition.aller_a(Etape::Cadre);
            }
            edition.reference_active = Some(id);
            edition.reference_saisie = None;
            edition.disposition = Disposition::Partagee;
            projet.info(
                "Calque importé sur toute la largeur de la carte. Calez-le : « Caler » (deux repères \
                 de distance connue), puis « Déplacer ».",
            );
        }
        Err(e) => projet.echec(format!("Import refusé : {e}")),
    }
}

/// Convertit une image (vue satellite, plan) vers la convention des cartes sources et importe la carte couleurs et
/// la carte de relief proposée ; prépare les altitudes du noir et du blanc et le lissage conseillé.
fn convertir_image(projet: &mut Projet, edition: &mut Edition, chemin: &Path) {
    let debut = std::time::Instant::now();
    match projet.carte.convertir_et_importer_fichier(chemin) {
        Ok((_couleurs, relief, c)) => {
            if edition.etape != Etape::Cadre {
                edition.aller_a(Etape::Cadre);
            }
            // Le relief proposé est actif : « Appliquer comme relief » vise le bon calque (le calque couleurs lu en gris
            // inverserait montagnes et plaines). Les deux calques ont le même calage à l'import.
            edition.reference_active = Some(relief);
            edition.relief_niveaux = mcf_carte::relief_image::Niveaux::default();
            edition.reference_saisie = None;
            edition.disposition = Disposition::Partagee;
            edition.relief_noir_m = c.noir_m;
            edition.relief_blanc_m = c.blanc_m;
            let m_par_px = projet
                .carte
                .references
                .references
                .get(&relief)
                .map_or(1.0, |r| r.m_par_px);
            edition.relief_lissage_m =
                mcf_carte::relief_image::lissage_conseille(c.noir_m, c.blanc_m, m_par_px);
            let parts: Vec<String> = c
                .parts
                .iter()
                .filter(|(_, p)| *p >= 0.005)
                .map(|(k, p)| format!("{} {:.0} %", k.nom(), p * 100.0))
                .collect();
            let m = &projet.carte.manifeste;
            let plage = if m.altitude_min_m <= c.noir_m && c.blanc_m <= m.altitude_max_m {
                String::new()
            } else {
                format!(
                    " ⚠ La plage d'altitude de la carte ({} à {} m) ne contient pas {} à {} m : créez la carte avec \
                     ces altitudes pour appliquer le relief.",
                    m.altitude_min_m, m.altitude_max_m, c.noir_m, c.blanc_m
                )
            };
            projet.info(format!(
                "Converti en {:.1} s : {}. Le relief proposé est le calque actif : réglez noir, blanc et niveaux, puis \
                 « Appliquer comme relief » (relief déduit, à vérifier ; routes non extraites). Si vous recalez le \
                 calque couleurs, recopiez son calage sur le relief (« Même calage que… »).{plage}",
                debut.elapsed().as_secs_f64(),
                parts.join(", ")
            ));
        }
        Err(e) => projet.echec(format!("Conversion refusée : {e}")),
    }
}

/// Chemins choisis dans une fenêtre native ou déposés sur la fenêtre de l'éditeur.
fn recevoir_fichiers(
    projet: &mut Projet,
    edition: &mut Edition,
    dialogue: &Dialogue,
    deposes: &mut MessageReader<FileDragAndDrop>,
) {
    let mut chemins: Vec<(Option<Cible>, PathBuf)> = dialogue
        .recevoir()
        .map(|(cible, chemin)| (Some(cible), chemin))
        .into_iter()
        .collect();
    chemins.extend(deposes.read().filter_map(|m| match m {
        FileDragAndDrop::DroppedFile { path_buf, .. } => Some((None, path_buf.clone())),
        _ => None,
    }));
    for (cible, chemin) in chemins {
        // Un dossier déposé est un projet de carte ; un fichier déposé, une image de référence.
        let cible = cible.unwrap_or(if chemin.is_dir() {
            Cible::DossierProjet
        } else {
            Cible::ImageReference
        });
        match cible {
            Cible::ImageReference => importer_image(projet, edition, &chemin),
            Cible::ImageAConvertir => convertir_image(projet, edition, &chemin),
            Cible::DossierProjet => {
                edition.chemin = chemin.display().to_string();
                if edition.etape != Etape::Cadre {
                    edition.aller_a(Etape::Cadre);
                }
                projet.info(format!(
                    "Dossier choisi : {}. « Ouvrir » pour charger la carte qu'il contient, « Enregistrer ici » \
                     s'il est neuf ou vide.",
                    chemin.display()
                ));
            }
        }
    }
}

/// Consignes à donner à une IA pour produire une carte source (`docs/PROMPT_CARTE_IA.md`).
const PROMPT_CARTE_IA: &str = include_str!("../../../../../docs/PROMPT_CARTE_IA.md");

/// Calques de référence : importer une image, la régler, la caler (spec §8). Les réglages s'affichent en direct et
/// ne sont écrits (une étape d'historique) qu'avec « Appliquer ».
fn calques_reference(ui: &mut egui::Ui, projet: &mut Projet, edition: &mut Edition, dialogue: &Dialogue) {
    theme::titre_section(ui, "Calques de référence", None);
    ui.label(
        egui::RichText::new(
            "Une image (plan, satmap, croquis) posée dans le Plan pour décalquer routes, relief et bâti. \
             Elle ne crée rien toute seule.",
        )
        .small()
        .weak(),
    );
    ui.horizontal_wrapped(|ui| {
        let ouvert = dialogue.ouvert();
        if ui
            .add_enabled(!ouvert, egui::Button::new("Importer une image…"))
            .on_hover_text("Choisir un PNG (ou le glisser-déposer sur la fenêtre)")
            .clicked()
        {
            dialogue.ouvrir(Cible::ImageReference);
        }
        if ui
            .add_enabled(!ouvert, egui::Button::new(format!("{}  Convertir une carte…", crate::icones::ACTUALISER)))
            .on_hover_text(
                "Vue satellite ou plan illustré → carte couleurs (aplats de la convention) + relief proposé (déduit, \
                 à vérifier). Les routes ne sont pas extraites.",
            )
            .clicked()
        {
            dialogue.ouvrir(Cible::ImageAConvertir);
        }
        if ouvert {
            ui.spinner();
        }
    });
    if ui
        .button("📋 Copier la convention")
        .on_hover_text(
            "Copie les consignes (palette, carte couleurs, carte de relief en gris) à donner à une IA pour produire \
             une carte que l'éditeur sait relever.",
        )
        .clicked()
    {
        ui.ctx().copy_text(PROMPT_CARTE_IA.to_owned());
        projet.info("Convention copiée : collez-la dans la demande à l'IA (remplir les valeurs entre crochets).");
    }
    ui.collapsing("Ou saisir le chemin", |ui| {
        ui.text_edit_singleline(&mut edition.chemin_image);
        if ui.button("Importer ce chemin").clicked() {
            let chemin = PathBuf::from(edition.chemin_image.trim().trim_matches('"'));
            importer_image(projet, edition, &chemin);
        }
    });
    // Calque retiré (annuler, autre carte) : on oublie la saisie.
    if edition
        .reference_active
        .is_some_and(|id| !projet.carte.references.references.contains_key(&id))
    {
        edition.reference_active = None;
        edition.reference_saisie = None;
    }
    let liste: Vec<_> = projet
        .carte
        .references
        .references
        .iter()
        .map(|(id, r)| (*id, r.nom.clone(), r.visible))
        .collect();
    for (id, nom, visible) in liste {
        ui.horizontal_wrapped(|ui| {
            let mut v = visible;
            if ui.checkbox(&mut v, "").on_hover_text("Afficher").changed() {
                let r = projet.carte.modifier_reference(id, "Afficher un calque", |r| {
                    r.visible = v;
                    Ok(())
                });
                if let Err(e) = r {
                    projet.echec(e);
                }
            }
            let actif = edition.reference_active == Some(id);
            if ui.selectable_label(actif, nom).clicked() && !actif {
                edition.reference_active = Some(id);
                edition.reference_saisie = None;
            }
            if ui
                .small_button("🗑")
                .on_hover_text("Retirer (annulable)")
                .clicked()
            {
                let r = projet.carte.retirer_reference(id);
                projet.resultat(r, |()| "Calque retiré (Ctrl+Z pour l'annuler).".into());
            }
        });
    }
    let Some(id) = edition.reference_active else {
        return;
    };
    let Some(enregistre) = projet.carte.references.references.get(&id).cloned() else {
        return;
    };
    if edition.reference_saisie.as_ref().is_none_or(|(i, _)| *i != id) {
        edition.reference_saisie = Some((id, enregistre.clone()));
    }
    let Some((_, saisie)) = edition.reference_saisie.as_mut() else {
        return;
    };
    let (min, max) = mcf_carte::references::ECHELLE_M_PAR_PX;
    theme::curseur(ui, "Opacité", &mut saisie.opacite, 0.05..=1.0, "", false);
    egui::Grid::new("reference").num_columns(2).show(ui, |ui| {
        ui.label("Échelle");
        let vitesse = saisie.m_par_px * 0.002;
        ui.add(
            egui::DragValue::new(&mut saisie.m_par_px)
                .speed(vitesse)
                .range(min..=max)
                .suffix(" m/pixel"),
        );
        ui.end_row();
        ui.label("Rotation");
        ui.add(
            egui::DragValue::new(&mut saisie.rotation_deg)
                .speed(0.1)
                .range(-360.0..=360.0)
                .suffix(" °"),
        );
        ui.end_row();
        ui.label("Coin haut gauche");
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::DragValue::new(&mut saisie.coin[0]).speed(1.0).prefix("x "));
            ui.add(egui::DragValue::new(&mut saisie.coin[1]).speed(1.0).prefix("z "));
        });
        ui.end_row();
    });
    let largeur = f64::from(saisie.largeur_px) * saisie.m_par_px;
    let hauteur = f64::from(saisie.hauteur_px) * saisie.m_par_px;
    ui.label(
        egui::RichText::new(format!(
            "Image : {} × {} pixels, soit {largeur:.0} × {hauteur:.0} m.",
            saisie.largeur_px, saisie.hauteur_px
        ))
        .small(),
    );
    let modifie = *saisie != enregistre;
    let nouveau = saisie.clone();
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(modifie, egui::Button::new("Appliquer")).clicked() {
            let r = projet
                .carte
                .modifier_reference(id, "Régler un calque de référence", |r| {
                    *r = nouveau;
                    Ok(())
                });
            projet.resultat(r, |()| "Réglages du calque appliqués.".into());
            edition.reference_saisie = None;
        }
        if ui.add_enabled(modifie, egui::Button::new("Rétablir")).clicked() {
            edition.reference_saisie = None;
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (outil, texte, aide) in [
            (
                Outil::DeplacerReference,
                "✋ Déplacer",
                "Glisser dans le Plan pour déplacer le calque.",
            ),
            (
                Outil::CalerReference,
                "📏 Caler",
                "Cliquer deux repères de l'image dont on connaît la distance (graduations de l'échelle, deux villes…).",
            ),
        ] {
            if ui
                .selectable_label(edition.outil == outil, texte)
                .on_hover_text(aide)
                .clicked()
            {
                edition.outil = outil;
                edition.points.clear();
                edition.reference_saisie = None;
            }
        }
    });
    if edition.outil == Outil::CalerReference {
        ui.label(egui::RichText::new(format!("Repères posés : {} / 2", edition.points.len().min(2))).small());
        ui.horizontal_wrapped(|ui| {
            ui.label("Distance réelle");
            ui.add(
                egui::DragValue::new(&mut edition.distance_calage)
                    .speed(10.0)
                    .range(0.1..=1_000_000.0)
                    .suffix(" m"),
            );
        });
        if ui
            .add_enabled(edition.points.len() >= 2, egui::Button::new("Caler l'échelle"))
            .clicked()
        {
            let (a, b, dist) = (edition.points[0], edition.points[1], edition.distance_calage);
            let r = projet
                .carte
                .modifier_reference(id, "Caler un calque de référence", |r| {
                    r.caler_distance(a, b, dist)
                });
            projet.resultat(r, |()| {
                "Échelle calée : le premier repère n'a pas bougé. « Déplacer » pour le poser au bon endroit.".into()
            });
            edition.points.clear();
        }
    }
    meme_calage(ui, projet, edition, id);
    relief_depuis_calque(ui, projet, edition, id);
}

/// Recopie le calage d'un autre calque de même cadrage (carte couleurs et carte de relief d'une même zone) : même coin,
/// même rotation, et une échelle ramenée à la largeur en pixels de ce calque.
fn meme_calage(ui: &mut egui::Ui, projet: &mut Projet, edition: &mut Edition, id: mcf_carte::Id) {
    let autres: Vec<_> = projet
        .carte
        .references
        .references
        .iter()
        .filter(|(i, _)| **i != id)
        .map(|(i, r)| (*i, r.clone()))
        .collect();
    if autres.is_empty() {
        return;
    }
    ui.menu_button("Même calage que…", |ui| {
        for (_, modele) in autres {
            if ui.button(&modele.nom).clicked() {
                let r = projet.carte.modifier_reference(id, "Recopier un calage", |r| {
                    r.coin = modele.coin;
                    r.rotation_deg = modele.rotation_deg;
                    r.m_par_px = modele.m_par_px * f64::from(modele.largeur_px) / f64::from(r.largeur_px);
                    Ok(())
                });
                projet.resultat(r, |()| {
                    format!("Calage recopié de « {} » (même cadrage supposé).", modele.nom)
                });
                edition.reference_saisie = None;
                ui.close();
            }
        }
    })
    .response
    .on_hover_text("Pour deux images du même cadrage : la carte couleurs déjà calée et sa carte de relief.");
}

/// Applique le calque actif comme carte de relief en niveaux de gris (noir = bas, blanc = haut, transparent = rien).
fn relief_depuis_calque(ui: &mut egui::Ui, projet: &mut Projet, edition: &mut Edition, id: mcf_carte::Id) {
    ui.add_space(4.0);
    theme::titre_section(ui, "Relief depuis ce calque", None);
    ui.label(
        egui::RichText::new(
            "Image en niveaux de gris : noir = altitude du noir, blanc = altitude du blanc, transparent = relief \
             inchangé. Calez-la d'abord (« Même calage que… »).",
        )
        .small()
        .weak(),
    );
    let (min, max) = (
        projet.carte.manifeste.altitude_min_m,
        projet.carte.manifeste.altitude_max_m,
    );
    egui::Grid::new("relief_calque").num_columns(2).show(ui, |ui| {
        ui.label("Noir");
        ui.add(
            egui::DragValue::new(&mut edition.relief_noir_m)
                .range(min..=max)
                .speed(1.0)
                .suffix(" m"),
        );
        ui.end_row();
        ui.label("Blanc");
        ui.add(
            egui::DragValue::new(&mut edition.relief_blanc_m)
                .range(min..=max)
                .speed(1.0)
                .suffix(" m"),
        );
        ui.end_row();
        ui.label("Lissage");
        ui.add(
            egui::DragValue::new(&mut edition.relief_lissage_m)
                .range(0.0..=mcf_carte::relief_image::LISSAGE_MAX_M)
                .speed(1.0)
                .suffix(" m"),
        )
        .on_hover_text("Adoucit les marches des 256 niveaux de gris (0 = aucun).");
        ui.end_row();
    });
    // Niveaux : équilibrer clair et foncé sans retoucher l'image.
    let n = &mut edition.relief_niveaux;
    let deux = || theme::OptionsCurseur {
        decimales: Some(2),
        ..Default::default()
    };
    theme::curseur_options(ui, "Gris du noir", &mut n.gris_noir, 0.0..=0.99, "", deux())
        .on_hover_text("Tout gris plus sombre que celui-ci prend l'altitude du noir.");
    theme::curseur_options(ui, "Gris du blanc", &mut n.gris_blanc, 0.01..=1.0, "", deux()).on_hover_text(
        "Tout gris plus clair que celui-ci prend l'altitude du blanc : baissez-le pour monter les reliefs.",
    );
    if n.gris_blanc <= n.gris_noir + 0.01 {
        n.gris_blanc = (n.gris_noir + 0.01).min(1.0);
    }
    theme::curseur_options(
        ui,
        "Courbe",
        &mut n.courbe,
        0.2..=5.0,
        "",
        theme::OptionsCurseur { log: true, ..deux() },
    )
    .on_hover_text(
        "1 = linéaire. Plus de 1 : plaines plus basses, sommets gardés. Moins de 1 : plaines relevées.",
    );
    ui.label(egui::RichText::new("Peindre le calque (Ctrl+clic : prendre le gris)").small());
    ui.horizontal_wrapped(|ui| {
        for m in mcf_carte::relief_image::PinceauCalque::TOUS {
            let outil = Outil::PeindreCalque(m);
            if ui.selectable_label(edition.outil == outil, m.nom()).clicked() {
                edition.outil = outil;
            }
        }
    });
    theme::curseur(ui, "Rayon", &mut edition.calque_rayon_m, 5.0..=5000.0, "m", true);
    theme::curseur(ui, "Force", &mut edition.calque_force, 0.05..=1.0, "/ s", false);
    theme::curseur(ui, "Gris visé", &mut edition.calque_gris, 0.0..=1.0, "", false)
        .on_hover_text("Gris visé par le pinceau Niveau.");
    if ui.small_button("Niveaux par défaut").clicked() {
        edition.relief_niveaux = mcf_carte::relief_image::Niveaux::default();
    }
    let conseille = projet.carte.references.references.get(&id).map_or(0.0, |r| {
        mcf_carte::relief_image::lissage_conseille(edition.relief_noir_m, edition.relief_blanc_m, r.m_par_px)
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(format!(
                "Plage de la carte : {min} à {max} m. Lissage conseillé : {conseille} m (efface les marches des \
                 256 niveaux de gris)."
            ))
            .small()
            .weak(),
        );
        if ui.small_button("Prendre").clicked() {
            edition.relief_lissage_m = conseille;
        }
    });
    if ui
        .button(format!("{}  Appliquer comme relief", crate::icones::RELIEF))
        .clicked()
    {
        let r = projet.carte.relief_depuis_reference(
            id,
            edition.relief_noir_m,
            edition.relief_blanc_m,
            edition.relief_lissage_m,
            &edition.relief_niveaux,
        );
        projet.resultat(r, |n| {
            format!(
                "Relief appliqué : {n} points modifiés. Réglez et réappliquez autant que nécessaire (chaque \
                 application remplace la précédente, Ctrl+Z pour annuler)."
            )
        });
    }
}

#[cfg(test)]
mod tests_reglage {
    use super::*;

    #[test]
    fn saisie_numerique_bornee_validee_en_une_seule_modification() {
        fn image(ctx: &egui::Context, events: Vec<egui::Event>) -> (Option<f64>, egui::Rect) {
            let mut valeur = None;
            let mut rect = egui::Rect::NOTHING;
            let mut sortie = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let r = ui.scope(|ui| {
                        reglage(ui, egui::Id::new("cascade_a_test"), 30.0, 0.0..=200.0, " m", 0.1)
                    });
                    valeur = r.inner;
                    rect = r.response.rect;
                },
            );
            sortie.textures_delta.clear();
            (valeur, rect)
        }
        let ctx = egui::Context::default();
        let (_, rect) = image(&ctx, vec![]);
        let pos = rect.center();
        let bouton = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        image(&ctx, vec![egui::Event::PointerMoved(pos), bouton(true)]);
        image(&ctx, vec![bouton(false)]);
        image(&ctx, vec![]);
        // Ajouter deux chiffres au nombre existant dépasse la borne. La correction doit être appliquée
        // seulement à la validation, sans créer deux étapes d'historique pendant la frappe.
        assert_eq!(image(&ctx, vec![egui::Event::Text("4".into())]).0, None);
        assert_eq!(image(&ctx, vec![egui::Event::Text("0".into())]).0, None);
        let entree = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert_eq!(image(&ctx, vec![entree]).0, Some(200.0));
    }
}

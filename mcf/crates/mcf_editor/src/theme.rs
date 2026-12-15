//! Système de style de l'éditeur (spec `mcf/docs/editeur-ui.md`) : jetons de couleur, typographie, style egui
//! complet, et composants partagés par les trois modules (Carte, Scènes, Interfaces).
//!
//! Règle : un module n'écrit pas de couleur en dur. Il prend un jeton de [`couleur`] ou un composant d'ici.

use bevy_egui::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Margin, Rect, Response, RichText,
    Sense, Shadow, Stroke, StrokeKind, TextStyle, Ui, Vec2, vec2,
};

use crate::polices::TITRE;

/// Jetons de couleur. Bleu nuit et cyan, l'identité du moteur (logo `mcf/branding`, thème du prototype 2D).
pub mod couleur {
    use bevy_egui::egui::Color32;

    /// Fond le plus sombre : barre du haut, barre d'état, rail des étapes.
    pub const FOND_APP: Color32 = Color32::from_rgb(11, 14, 19);
    /// Panneaux latéraux et barres d'outils.
    pub const PANNEAU: Color32 = Color32::from_rgb(17, 21, 27);
    /// Cartes, boutons, champs au repos.
    pub const SURFACE: Color32 = Color32::from_rgb(24, 29, 37);
    /// Survol.
    pub const SURFACE_HAUTE: Color32 = Color32::from_rgb(32, 38, 48);
    /// Appui.
    pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(41, 48, 60);
    /// Fond des champs de saisie (creusé).
    pub const CHAMP: Color32 = Color32::from_rgb(10, 13, 17);
    /// Traits fins (séparateurs, contours).
    pub const BORD: Color32 = Color32::from_rgb(33, 39, 49);
    /// Contour au survol.
    pub const BORD_FORT: Color32 = Color32::from_rgb(52, 61, 75);

    /// Texte principal.
    pub const TEXTE: Color32 = Color32::from_rgb(226, 232, 240);
    /// Texte secondaire (libellés).
    pub const TEXTE_DOUX: Color32 = Color32::from_rgb(164, 174, 190);
    /// Titres de section, unités, astuces (contraste ≥ 4,5:1 sur le panneau).
    pub const TEXTE_FAIBLE: Color32 = Color32::from_rgb(124, 134, 152);

    /// Accent (cyan du moteur) : état actif, action principale.
    pub const ACCENT: Color32 = Color32::from_rgb(83, 221, 242);
    /// Accent clair : texte accentué sur fond sombre, liens.
    pub const ACCENT_CLAIR: Color32 = Color32::from_rgb(150, 236, 250);
    /// Fond teinté d'accent : outil actif dans une grille de tuiles.
    pub const ACCENT_FOND: Color32 = Color32::from_rgb(16, 50, 60);
    /// Texte posé sur l'accent plein.
    pub const SUR_ACCENT: Color32 = Color32::from_rgb(6, 22, 28);
    /// Sélection (texte sélectionné, curseurs remplis) : cyan sourd, texte clair lisible dessus.
    pub const SELECTION: Color32 = Color32::from_rgb(28, 112, 132);

    /// Sens (repris des notifications).
    pub const INFO: Color32 = Color32::from_rgb(64, 156, 255);
    pub const ATTENTION: Color32 = Color32::from_rgb(240, 166, 60);
    pub const ERREUR: Color32 = Color32::from_rgb(235, 87, 87);
}

/// Espacements (échelle de 4).
pub mod espace {
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const L: f32 = 16.0;
}

/// Hauteurs fixes de la coque.
pub const HAUTEUR_BARRE_HAUT: f32 = 38.0;
pub const HAUTEUR_BARRE_OUTILS: f32 = 40.0;
pub const HAUTEUR_BARRE_ETAT: f32 = 26.0;
/// Colonne des libellés d'une ligne de réglage.
pub const LARGEUR_LIBELLE: f32 = 112.0;

/// Police des titres (demi-gras).
pub fn police_titre(taille: f32) -> FontId {
    FontId::new(taille, FontFamily::Name(TITRE.into()))
}

/// Style commun aux trois modules : à poser une fois sur le contexte egui.
pub fn appliquer(ctx: &egui::Context) {
    use couleur::*;
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, police_titre(16.0)),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ]
        .into();

        let sp = &mut s.spacing;
        sp.item_spacing = vec2(8.0, 6.0);
        sp.button_padding = vec2(10.0, 4.0);
        sp.interact_size = vec2(28.0, 24.0);
        sp.window_margin = Margin::same(12);
        sp.menu_margin = Margin::same(6);
        sp.indent = 14.0;
        sp.slider_rail_height = 4.0;
        sp.icon_width = 15.0;
        sp.icon_width_inner = 9.0;
        sp.icon_spacing = 6.0;
        sp.combo_width = 120.0;
        sp.tooltip_width = 360.0;
        sp.scroll = egui::style::ScrollStyle::thin();

        let v = &mut s.visuals;
        v.dark_mode = true;
        v.override_text_color = None;
        v.panel_fill = PANNEAU;
        v.window_fill = SURFACE;
        v.window_stroke = Stroke::new(1.0, BORD_FORT);
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(6);
        v.window_shadow = Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(120),
        };
        v.popup_shadow = Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(110),
        };
        v.extreme_bg_color = CHAMP;
        v.text_edit_bg_color = Some(CHAMP);
        v.faint_bg_color = Color32::from_rgb(27, 30, 36);
        v.code_bg_color = SURFACE;
        v.hyperlink_color = ACCENT_CLAIR;
        v.warn_fg_color = ATTENTION;
        v.error_fg_color = ERREUR;
        v.selection.bg_fill = SELECTION;
        v.selection.stroke = Stroke::new(1.0, TEXTE);
        v.slider_trailing_fill = true;
        v.collapsing_header_frame = false;
        v.indent_has_left_vline = true;
        v.striped = false;
        v.interact_cursor = Some(CursorIcon::PointingHand);
        v.disabled_alpha = 0.4;

        let rayon = CornerRadius::same(4);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PANNEAU;
        w.noninteractive.weak_bg_fill = PANNEAU;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORD);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXTE_DOUX);
        w.noninteractive.corner_radius = rayon;
        w.noninteractive.expansion = 0.0;

        w.inactive.bg_fill = SURFACE_HAUTE;
        w.inactive.weak_bg_fill = SURFACE;
        w.inactive.bg_stroke = Stroke::new(1.0, BORD);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXTE);
        w.inactive.corner_radius = rayon;
        w.inactive.expansion = 0.0;

        w.hovered.bg_fill = SURFACE_ACTIVE;
        w.hovered.weak_bg_fill = SURFACE_HAUTE;
        w.hovered.bg_stroke = Stroke::new(1.0, BORD_FORT);
        w.hovered.fg_stroke = Stroke::new(1.0, TEXTE);
        w.hovered.corner_radius = rayon;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = SURFACE_ACTIVE;
        w.active.weak_bg_fill = SURFACE_ACTIVE;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.0, TEXTE);
        w.active.corner_radius = rayon;
        w.active.expansion = 0.0;

        w.open.bg_fill = SURFACE_HAUTE;
        w.open.weak_bg_fill = SURFACE_HAUTE;
        w.open.bg_stroke = Stroke::new(1.0, BORD_FORT);
        w.open.fg_stroke = Stroke::new(1.0, TEXTE);
        w.open.corner_radius = rayon;
        w.open.expansion = 0.0;
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Cadres de la coque
// ---------------------------------------------------------------------------------------------------------------

/// Barre du haut du moteur (onglets des modules).
pub fn cadre_barre_haut() -> egui::Frame {
    egui::Frame::new()
        .fill(couleur::FOND_APP)
        .inner_margin(Margin::symmetric(12, 0))
}

/// Barre d'outils d'un module.
pub fn cadre_barre_outils() -> egui::Frame {
    egui::Frame::new()
        .fill(couleur::PANNEAU)
        .stroke(Stroke::new(1.0, couleur::BORD))
        .inner_margin(Margin::symmetric(10, 0))
}

/// Barre d'état d'un module.
pub fn cadre_barre_etat() -> egui::Frame {
    egui::Frame::new()
        .fill(couleur::FOND_APP)
        .inner_margin(Margin::symmetric(12, 0))
}

/// Panneau latéral.
pub fn cadre_panneau() -> egui::Frame {
    egui::Frame::new()
        .fill(couleur::PANNEAU)
        .inner_margin(Margin::symmetric(12, 10))
}

/// Barre d'état commune : icône de sens + message.
pub fn barre_etat(racine: &mut egui::Ui, message: &str, erreur: bool) {
    egui::Panel::bottom("etat")
        .frame(cadre_barre_etat())
        .exact_size(HAUTEUR_BARRE_ETAT)
        .show_separator_line(false)
        .show(racine, |ui| {
            rangee_barre(ui, HAUTEUR_BARRE_ETAT, |ui| {
                let sens = if erreur { Sens::Erreur } else { Sens::Info };
                ui.label(RichText::new(sens.icone()).small().color(sens.couleur()));
                ui.add(
                    egui::Label::new(RichText::new(message).small().color(couleur::TEXTE_DOUX)).truncate(),
                );
            });
        });
}

// ---------------------------------------------------------------------------------------------------------------
// Textes
// ---------------------------------------------------------------------------------------------------------------

/// Titre de panneau (16, demi-gras) ; `droite` dessine des actions alignées à droite.
pub fn titre_panneau(ui: &mut Ui, titre: &str, droite: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(titre)
                .font(police_titre(16.0))
                .color(couleur::TEXTE),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), droite);
    });
    ui.add_space(espace::XS);
}

/// Titre de section : petites capitales espacées, couleur faible ; aide en bulle « ? » si donnée.
pub fn titre_section(ui: &mut Ui, titre: &str, aide: Option<&str>) {
    ui.add_space(espace::S);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(titre.to_uppercase())
                .font(police_titre(11.0))
                .extra_letter_spacing(0.8)
                .color(couleur::TEXTE_FAIBLE),
        );
        if let Some(a) = aide {
            bulle_aide(ui, a);
        }
    });
    ui.add_space(2.0);
}

/// Petit rond « ? » dont la bulle donne l'aide (au lieu d'un paragraphe toujours affiché).
pub fn bulle_aide(ui: &mut Ui, texte: &str) -> Response {
    let (rect, rep) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    let couleur_rond = if rep.hovered() {
        couleur::ACCENT_CLAIR
    } else {
        couleur::TEXTE_FAIBLE
    };
    let p = ui.painter();
    p.circle_stroke(rect.center(), 6.5, Stroke::new(1.2, couleur_rond));
    p.text(
        rect.center() + vec2(0.0, 0.5),
        Align2::CENTER_CENTER,
        "?",
        police_titre(10.0),
        couleur_rond,
    );
    rep.on_hover_text(texte)
}

/// Texte d'astuce discret (une ligne courte).
pub fn astuce(ui: &mut Ui, texte: impl Into<String>) {
    ui.label(RichText::new(texte.into()).small().color(couleur::TEXTE_FAIBLE));
}

/// Message coloré selon son sens.
pub fn message(ui: &mut Ui, sens: Sens, texte: impl Into<String>) -> Response {
    ui.horizontal(|ui| {
        ui.label(RichText::new(sens.icone()).color(sens.couleur()));
        ui.label(RichText::new(texte.into()).color(couleur::TEXTE_DOUX));
    })
    .response
}

/// Sens d'un message.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sens {
    Info,
    Attention,
    Erreur,
}

impl Sens {
    pub const fn couleur(self) -> Color32 {
        match self {
            Self::Info => couleur::INFO,
            Self::Attention => couleur::ATTENTION,
            Self::Erreur => couleur::ERREUR,
        }
    }

    pub const fn icone(self) -> &'static str {
        match self {
            Self::Info => crate::icones::INFO,
            Self::Attention => crate::icones::ATTENTION,
            Self::Erreur => crate::icones::ERREUR,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Réglages
// ---------------------------------------------------------------------------------------------------------------

/// Ligne de réglage alignée : libellé dans une colonne fixe, contrôle à droite sur le reste de la largeur.
pub fn reglage<R>(ui: &mut Ui, libelle: &str, controle: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(
            vec2(LARGEUR_LIBELLE, ui.spacing().interact_size.y),
            Sense::hover(),
        );
        ui.painter().text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            libelle,
            FontId::new(13.0, FontFamily::Proportional),
            couleur::TEXTE_DOUX,
        );
        controle(ui)
    })
    .inner
}

/// Largeur fixe du champ de valeur d'un [`curseur`] (px).
pub const LARGEUR_VALEUR: f32 = 72.0;

/// Curseur aligné (libellé à gauche, valeur et unité à droite). `log` : échelle logarithmique.
///
/// Le champ de valeur a une largeur **fixe** ([`LARGEUR_VALEUR`]) et ne déborde jamais de la ligne (E6-2,
/// 2026-12-15) : avant, le champ en saisie était plus large que sa place, la ligne débordait, egui élargissait le
/// panneau, le curseur prenait la nouvelle largeur à l'image suivante, et le panneau s'ouvrait tout seul jusqu'au
/// bord de la fenêtre. Un texte trop long est coupé à l'affichage ; la valeur reste bornée à `plage`.
///
/// Seul curseur de l'éditeur : un `egui::Slider` brut ailleurs refait ce défaut (test
/// `aucun_curseur_brut_hors_du_theme`). Options supplémentaires : [`curseur_options`].
pub fn curseur<N: egui::emath::Numeric>(
    ui: &mut Ui,
    libelle: &str,
    valeur: &mut N,
    plage: std::ops::RangeInclusive<N>,
    unite: &str,
    log: bool,
) -> Response {
    curseur_options(
        ui,
        libelle,
        valeur,
        plage,
        unite,
        OptionsCurseur {
            log,
            ..Default::default()
        },
    )
}

/// Options facultatives d'un [`curseur_options`]. Défaut : échelle linéaire, sans pas, format d'egui.
#[derive(Default)]
pub struct OptionsCurseur<'a> {
    /// Échelle logarithmique.
    pub log: bool,
    /// Pas de la glissière (la saisie au clavier n'est pas arrondie : à l'appelant de le faire s'il le faut).
    pub pas: Option<f64>,
    /// Nombre fixe de décimales affichées.
    pub decimales: Option<usize>,
    /// Plus petite valeur positive d'une échelle logarithmique qui part de 0.
    pub plus_petit_positif: Option<f64>,
    /// Texte affiché pour une valeur (remplace le nombre et l'unité).
    pub format: Option<&'a dyn Fn(f64) -> String>,
    /// Lecture d'un texte saisi (avec `format`).
    pub lecture: Option<&'a dyn Fn(&str) -> Option<f64>>,
    /// Largeur du champ de valeur, si [`LARGEUR_VALEUR`] est trop étroit pour `format` (px).
    pub largeur_valeur: Option<f32>,
    /// La saisie au clavier n'est appliquée qu'à Entrée ou à la perte du focus (pas à chaque touche) : pour un
    /// réglage coûteux, avec `drag_stopped() || (changed() && !dragged())` côté appelant.
    pub valider_a_la_fin: bool,
}

/// [`curseur`] avec des options (pas, décimales, format…). Même garantie : la ligne ne déborde jamais.
pub fn curseur_options<N: egui::emath::Numeric>(
    ui: &mut Ui,
    libelle: &str,
    valeur: &mut N,
    plage: std::ops::RangeInclusive<N>,
    unite: &str,
    options: OptionsCurseur<'_>,
) -> Response {
    let largeur_valeur = options.largeur_valeur.unwrap_or(LARGEUR_VALEUR);
    reglage(ui, libelle, |ui| {
        let espace = ui.spacing().item_spacing.x;
        ui.spacing_mut().slider_width = (ui.available_width() - largeur_valeur - espace).max(60.0);
        let mut glissiere = egui::Slider::new(&mut *valeur, plage.clone())
            .logarithmic(options.log)
            .show_value(false);
        if let Some(pas) = options.pas {
            glissiere = glissiere.step_by(pas);
        }
        if let Some(p) = options.plus_petit_positif {
            glissiere = glissiere.smallest_positive(p);
        }
        let glissiere = ui.add(glissiere);
        let (rect, _) =
            ui.allocate_exact_size(vec2(largeur_valeur, ui.spacing().interact_size.y), Sense::hover());
        // Sous-zone hors de la mise en page de la ligne : ce qu'elle contient n'agrandit ni la ligne ni le panneau.
        let mut champ = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        champ.set_clip_rect(rect.intersect(ui.clip_rect()));
        let (min, max) = (plage.start().to_f64(), plage.end().to_f64());
        let mut saisie = egui::DragValue::new(valeur)
            .range(plage)
            .speed(((max - min).abs() / 200.0).max(1e-6))
            .update_while_editing(!options.valider_a_la_fin);
        if let Some(d) = options.decimales {
            saisie = saisie.fixed_decimals(d);
        }
        if let Some(format) = options.format {
            saisie = saisie.custom_formatter(move |v, _| format(v));
        } else if !unite.is_empty() {
            saisie = saisie.suffix(format!(" {unite}"));
        }
        if let Some(lecture) = options.lecture {
            saisie = saisie.custom_parser(lecture);
        }
        glissiere | champ.add(saisie)
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Boutons
// ---------------------------------------------------------------------------------------------------------------

/// Tuile d'outil (icône au-dessus du libellé), pour une grille d'outils.
pub fn tuile(ui: &mut Ui, icone: &str, libelle: &str, actif: bool, largeur: f32) -> Response {
    let (rect, rep) = ui.allocate_exact_size(vec2(largeur, 54.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let (fond, bord, texte) = if actif {
            (couleur::ACCENT_FOND, couleur::ACCENT, couleur::ACCENT_CLAIR)
        } else if rep.hovered() {
            (couleur::SURFACE_HAUTE, couleur::BORD_FORT, couleur::TEXTE)
        } else {
            (couleur::SURFACE, couleur::BORD, couleur::TEXTE_DOUX)
        };
        let p = ui.painter();
        p.rect_filled(rect, 6, fond);
        p.rect_stroke(rect, 6, Stroke::new(1.0, bord), StrokeKind::Inside);
        p.text(
            rect.center_top() + vec2(0.0, 18.0),
            Align2::CENTER_CENTER,
            icone,
            FontId::proportional(18.0),
            texte,
        );
        let police = FontId::new(11.5, FontFamily::Proportional);
        let galee = p.layout(libelle.to_owned(), police, texte, largeur - 6.0);
        let pos = rect.center_bottom() - vec2(galee.size().x / 2.0, galee.size().y + 6.0);
        p.galley(pos, galee, texte);
    }
    rep
}

/// Grille de tuiles : renvoie l'élément cliqué. `largeur_min` : largeur minimale d'une tuile.
pub fn tuiles<T: Copy>(
    ui: &mut Ui,
    elements: &[(T, &str, &str, &str)],
    actif: impl Fn(T) -> bool,
    largeur_min: f32,
) -> Option<T> {
    let espace_entre = 6.0;
    let dispo = ui.available_width();
    let colonnes = ((dispo + espace_entre) / (largeur_min + espace_entre))
        .floor()
        .max(1.0) as usize;
    let largeur = (dispo - espace_entre * (colonnes as f32 - 1.0)) / colonnes as f32;
    let mut clique = None;
    for rang in elements.chunks(colonnes) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = espace_entre;
            for &(v, icone, libelle, bulle) in rang {
                let mut rep = tuile(ui, icone, libelle, actif(v), largeur);
                if !bulle.is_empty() {
                    rep = rep.on_hover_text(bulle);
                }
                if rep.clicked() {
                    clique = Some(v);
                }
            }
        });
        ui.add_space(espace_entre - ui.spacing().item_spacing.y);
    }
    clique
}

/// Contrôle segmenté : choix exclusif court. Renvoie `true` si la valeur a changé.
pub fn segmente<T: PartialEq + Copy>(ui: &mut Ui, valeur: &mut T, choix: &[(T, &str, &str)]) -> bool {
    let mut change = false;
    let hauteur = ui.spacing().interact_size.y;
    let police = FontId::new(13.0, FontFamily::Proportional);
    let largeurs: Vec<f32> = choix
        .iter()
        .map(|(_, t, _)| {
            ui.painter()
                .layout_no_wrap((*t).to_owned(), police.clone(), Color32::WHITE)
                .size()
                .x
                + 20.0
        })
        .collect();
    let total: f32 = largeurs.iter().sum::<f32>() + 4.0;
    let (cadre, _) = ui.allocate_exact_size(vec2(total, hauteur), Sense::hover());
    ui.painter().rect_filled(cadre, 5, couleur::CHAMP);
    ui.painter()
        .rect_stroke(cadre, 5, Stroke::new(1.0, couleur::BORD), StrokeKind::Inside);
    let mut x = cadre.left() + 2.0;
    for ((v, texte, bulle), l) in choix.iter().zip(largeurs) {
        let r = Rect::from_min_size(egui::pos2(x, cadre.top() + 2.0), vec2(l, hauteur - 4.0));
        x += l;
        let id = ui.id().with(("segment", texte));
        let mut rep = ui.interact(r, id, Sense::click());
        let actif = *valeur == *v;
        let (fond, couleur_texte) = if actif {
            (couleur::SURFACE_ACTIVE, couleur::TEXTE)
        } else if rep.hovered() {
            (couleur::SURFACE, couleur::TEXTE)
        } else {
            (Color32::TRANSPARENT, couleur::TEXTE_DOUX)
        };
        ui.painter().rect_filled(r, 4, fond);
        if actif {
            ui.painter().line_segment(
                [
                    r.left_bottom() + vec2(6.0, -1.0),
                    r.right_bottom() + vec2(-6.0, -1.0),
                ],
                Stroke::new(2.0, couleur::ACCENT),
            );
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            *texte,
            police.clone(),
            couleur_texte,
        );
        if !bulle.is_empty() {
            rep = rep.on_hover_text(*bulle);
        }
        if rep.clicked() && !actif {
            *valeur = *v;
            change = true;
        }
    }
    change
}

/// Bouton de barre d'outils : icône (et libellé court si donné), fond seulement au survol ou s'il est actif.
pub fn bouton_outil(ui: &mut Ui, icone: &str, libelle: &str, actif: bool) -> Response {
    let texte = if libelle.is_empty() {
        icone.to_owned()
    } else {
        format!("{icone}  {libelle}")
    };
    let police = FontId::new(13.5, FontFamily::Proportional);
    let galee = ui.painter().layout_no_wrap(texte, police, couleur::TEXTE);
    let taille = vec2(galee.size().x + 16.0, 28.0);
    let (rect, rep) = ui.allocate_exact_size(taille, Sense::click());
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let (fond, bord, texte) = if actif {
            (couleur::ACCENT_FOND, couleur::ACCENT, couleur::ACCENT_CLAIR)
        } else if rep.hovered() && enabled {
            (couleur::SURFACE_HAUTE, couleur::BORD_FORT, couleur::TEXTE)
        } else {
            (Color32::TRANSPARENT, Color32::TRANSPARENT, couleur::TEXTE_DOUX)
        };
        let texte = if enabled { texte } else { texte.gamma_multiply(0.4) };
        let p = ui.painter();
        p.rect_filled(rect, 5, fond);
        if bord != Color32::TRANSPARENT {
            p.rect_stroke(rect, 5, Stroke::new(1.0, bord), StrokeKind::Inside);
        }
        let pos = rect.center() - galee.size() / 2.0;
        p.galley_with_override_text_color(pos, galee, texte);
    }
    rep
}

/// Bouton d'action principale (accent plein).
pub fn bouton_principal(ui: &mut Ui, texte: &str) -> Response {
    ui.add(
        egui::Button::new(
            RichText::new(texte)
                .color(couleur::SUR_ACCENT)
                .font(police_titre(13.5)),
        )
        .fill(couleur::ACCENT)
        .stroke(Stroke::NONE)
        .corner_radius(5),
    )
}

// ---------------------------------------------------------------------------------------------------------------
// Cartes
// ---------------------------------------------------------------------------------------------------------------

/// Carte repliable (un composant de l'inspecteur) : fond de surface, bord fin, en-tête cliquable (chevron, icône,
/// titre) et, si `retirable`, une croix à droite. Ouverte par défaut, état gardé par `id`. Renvoie `true` si la
/// croix est cliquée : l'appelant retire alors le composant.
pub fn carte_repliable(
    ui: &mut Ui,
    id: impl egui::AsIdSalt,
    icone: &str,
    titre: &str,
    retirable: bool,
    contenu: impl FnOnce(&mut Ui),
) -> bool {
    let mut retirer = false;
    egui::Frame::new()
        .fill(couleur::SURFACE)
        .stroke(Stroke::new(1.0, couleur::BORD))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let id = ui.make_persistent_id(id);
            let mut etat =
                egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
            let chevron = if etat.is_open() {
                crate::icones::CHEVRON_BAS
            } else {
                crate::icones::CHEVRON_DROITE
            };
            ui.horizontal(|ui| {
                let entete = ui.add(
                    egui::Label::new(
                        RichText::new(format!("{chevron}  {icone}  {titre}"))
                            .font(police_titre(13.0))
                            .color(couleur::TEXTE),
                    )
                    .selectable(false)
                    .sense(Sense::click()),
                );
                if entete.clicked() {
                    etat.toggle(ui);
                }
                if retirable {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(crate::icones::FERMER).color(couleur::TEXTE_FAIBLE),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Retirer ce composant")
                            .clicked()
                        {
                            retirer = true;
                        }
                    });
                }
            });
            etat.show_body_unindented(ui, |ui| {
                ui.add_space(espace::XS);
                contenu(ui);
            });
        });
    ui.add_space(6.0);
    retirer
}

/// Séparateur vertical fin, pour grouper les boutons d'une barre.
pub fn separateur_vertical(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 20.0), Sense::hover());
    ui.painter().line_segment(
        [rect.center_top(), rect.center_bottom()],
        Stroke::new(1.0, couleur::BORD_FORT),
    );
}

/// Pastille de couleur (revêtements, familles).
pub fn pastille(ui: &mut Ui, c: Color32) -> Response {
    let (rect, rep) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    ui.painter().rect_filled(rect.shrink(1.0), 3, c);
    ui.painter().rect_stroke(
        rect.shrink(1.0),
        3,
        Stroke::new(1.0, Color32::from_white_alpha(40)),
        StrokeKind::Inside,
    );
    rep
}

/// Ligne de choix avec pastille de couleur (liste de revêtements, de familles). Renvoie la réponse du clic.
pub fn choix_pastille(ui: &mut Ui, c: Color32, libelle: &str, actif: bool) -> Response {
    let largeur = ui.available_width();
    let (rect, rep) = ui.allocate_exact_size(vec2(largeur, 26.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if actif {
            p.rect_filled(rect, 4, couleur::ACCENT_FOND);
            p.rect_stroke(rect, 4, Stroke::new(1.0, couleur::ACCENT), StrokeKind::Inside);
        } else if rep.hovered() {
            p.rect_filled(rect, 4, couleur::SURFACE_HAUTE);
        }
        let carre = Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(12.0, 12.0));
        p.rect_filled(carre, 3, c);
        p.rect_stroke(
            carre,
            3,
            Stroke::new(1.0, Color32::from_white_alpha(40)),
            StrokeKind::Inside,
        );
        p.text(
            rect.left_center() + vec2(28.0, 0.0),
            Align2::LEFT_CENTER,
            libelle,
            FontId::new(13.5, FontFamily::Proportional),
            if actif {
                couleur::ACCENT_CLAIR
            } else {
                couleur::TEXTE
            },
        );
    }
    rep
}

/// État vide d'un panneau : icône, titre, astuce, centrés.
pub fn etat_vide(ui: &mut Ui, icone: &str, titre: &str, texte: &str) {
    ui.add_space(espace::L);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(icone).size(26.0).color(couleur::TEXTE_FAIBLE));
        ui.add_space(espace::XS);
        ui.label(
            RichText::new(titre)
                .font(police_titre(13.5))
                .color(couleur::TEXTE_DOUX),
        );
        ui.label(RichText::new(texte).small().color(couleur::TEXTE_FAIBLE));
    });
    ui.add_space(espace::L);
}

/// Onglet de la barre du haut : texte, souligné d'accent s'il est actif.
pub fn onglet(ui: &mut Ui, texte: &str, actif: bool) -> Response {
    let police = police_titre(13.5);
    let galee = ui
        .painter()
        .layout_no_wrap(texte.to_owned(), police, couleur::TEXTE);
    let taille = vec2(galee.size().x + 24.0, HAUTEUR_BARRE_HAUT);
    let (rect, rep) = ui.allocate_exact_size(taille, Sense::click());
    let couleur_texte = if actif {
        couleur::TEXTE
    } else if rep.hovered() {
        couleur::TEXTE_DOUX
    } else {
        couleur::TEXTE_FAIBLE
    };
    let p = ui.painter();
    if actif {
        p.line_segment(
            [
                rect.left_bottom() + vec2(8.0, -1.5),
                rect.right_bottom() + vec2(-8.0, -1.5),
            ],
            Stroke::new(2.5, couleur::ACCENT),
        );
    }
    p.galley_with_override_text_color(rect.center() - galee.size() / 2.0, galee, couleur_texte);
    rep
}

/// Logo du moteur réduit à 48 px (source : `mcf/branding/icone_256.png`, réduit par ImageMagick, Lanczos).
const LOGO_PNG: &[u8] = include_bytes!("../../../branding/icone_48.png");

/// Marque « MCF Engine » de la barre du haut : logo du moteur + nom.
pub fn marque(ui: &mut Ui) {
    let id = egui::Id::new("mcf_logo_moteur");
    let texture = ui
        .ctx()
        .data_mut(|d| d.get_temp::<egui::TextureHandle>(id))
        .or_else(|| {
            let image = mcf_carte::references::decoder_png(LOGO_PNG).ok()?;
            let taille = [image.largeur as usize, image.hauteur as usize];
            let couleurs = egui::ColorImage::from_rgba_unmultiplied(taille, &image.rgba);
            let t = ui
                .ctx()
                .load_texture("logo_moteur", couleurs, egui::TextureOptions::LINEAR);
            ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
            Some(t)
        });
    match texture {
        Some(t) => {
            ui.add(egui::Image::new((t.id(), vec2(22.0, 22.0))).corner_radius(5));
        }
        None => {
            let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
            ui.painter().rect_filled(rect, 5, couleur::ACCENT);
        }
    }
    ui.add_space(espace::S);
    ui.label(
        RichText::new("MCF Engine")
            .font(police_titre(14.0))
            .color(couleur::TEXTE),
    );
}

/// Point « modifications non enregistrées » à côté d'un nom de document.
pub fn nom_document(ui: &mut Ui, nom: &str, modifie: bool) -> Response {
    ui.horizontal(|ui| {
        ui.label(RichText::new(nom).font(police_titre(13.5)).color(couleur::TEXTE));
        if modifie {
            let (rect, rep) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.5, couleur::ACCENT);
            rep.on_hover_text("Modifications non enregistrées (Ctrl+S)");
        }
    })
    .response
}

/// Taille utile d'une barre de hauteur fixe : centre le contenu verticalement.
pub fn rangee_barre(ui: &mut Ui, hauteur: f32, contenu: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), hauteur),
        egui::Layout::left_to_right(egui::Align::Center),
        contenu,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rapport de contraste WCAG entre deux couleurs sRGB.
    fn contraste(a: Color32, b: Color32) -> f32 {
        fn lin(c: u8) -> f32 {
            let c = f32::from(c) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                bevy::math::ops::powf((c + 0.055) / 1.055, 2.4)
            }
        }
        let l = |c: Color32| 0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b());
        let (x, y) = (l(a), l(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn textes_lisibles_sur_les_fonds() {
        use couleur::*;
        for fond in [FOND_APP, PANNEAU, SURFACE] {
            assert!(contraste(TEXTE, fond) >= 7.0);
            assert!(contraste(TEXTE_DOUX, fond) >= 4.5);
            assert!(contraste(TEXTE_FAIBLE, fond) >= 4.0, "{fond:?}");
        }
        assert!(contraste(SUR_ACCENT, ACCENT) >= 4.5);
        assert!(contraste(ACCENT_CLAIR, ACCENT_FOND) >= 4.5);
        assert!(contraste(TEXTE, SELECTION) >= 4.5);
    }

    #[test]
    fn style_pose_sans_panique() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::polices::definitions());
        appliquer(&ctx);
        ctx.begin_pass(Default::default());
        assert_eq!(ctx.global_style().visuals.selection.bg_fill, couleur::SELECTION);
        // Les textures créées pendant la passe (atlas des polices) ne sont envoyées à aucun rendu : on les jette.
        ctx.end_pass().textures_delta.clear();
    }

    /// Un `egui::Slider` brut place sa valeur dans la ligne : en saisie, elle déborde et le panneau s'élargit tout
    /// seul (E6-2). Seul `theme::curseur_options` en crée un, avec un champ de valeur de largeur fixe.
    #[test]
    fn aucun_curseur_brut_hors_du_theme() {
        fn parcourir(dossier: &std::path::Path, trouves: &mut Vec<String>) {
            for entree in std::fs::read_dir(dossier).expect("dossier des sources lisible") {
                let chemin = entree.expect("entrée du dossier lisible").path();
                if chemin.is_dir() {
                    parcourir(&chemin, trouves);
                } else if chemin.extension().is_some_and(|e| e == "rs") && !chemin.ends_with("theme.rs") {
                    let texte = std::fs::read_to_string(&chemin).expect("fichier source lisible");
                    for (n, ligne) in texte.lines().enumerate() {
                        if ligne.contains("Slider::new") {
                            trouves.push(format!("{}:{}", chemin.display(), n + 1));
                        }
                    }
                }
            }
        }
        let mut trouves = Vec::new();
        parcourir(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut trouves,
        );
        assert!(
            trouves.is_empty(),
            "curseurs bruts (utiliser theme::curseur) : {trouves:#?}"
        );
    }

    /// Une valeur au texte très long (format, unité) est coupée : la ligne ne dépasse jamais la largeur du panneau.
    #[test]
    fn curseur_ne_deborde_jamais_de_sa_ligne() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::polices::definitions());
        appliquer(&ctx);
        let entree = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        let long = |_: f64| "valeur très longue ".repeat(8);
        for _ in 0..3 {
            // Les textures (atlas des polices) ne sont envoyées à aucun rendu : on les jette.
            ctx.run_ui(entree(), |ui| {
                ui.set_max_width(260.0);
                let (mut a, mut b, mut c) = (0.5_f32, 7_u32, 12.0_f64);
                curseur(
                    ui,
                    "Simple",
                    &mut a,
                    0.0..=1.0,
                    "unité très longue pour déborder",
                    false,
                );
                curseur_options(
                    ui,
                    "Format",
                    &mut b,
                    0..=364,
                    "",
                    OptionsCurseur {
                        format: Some(&long),
                        largeur_valeur: Some(110.0),
                        ..Default::default()
                    },
                );
                curseur_options(
                    ui,
                    "Options",
                    &mut c,
                    0.0..=500.0,
                    "× jeu",
                    OptionsCurseur {
                        log: true,
                        plus_petit_positif: Some(0.1),
                        pas: Some(0.5),
                        decimales: Some(6),
                        valider_a_la_fin: true,
                        ..Default::default()
                    },
                );
                assert!(
                    ui.min_rect().width() <= ui.max_rect().width() + 0.5,
                    "ligne de {} px dans {} px",
                    ui.min_rect().width(),
                    ui.max_rect().width()
                );
            })
            .textures_delta
            .clear();
        }
    }
}

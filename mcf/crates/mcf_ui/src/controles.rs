//! Contrôles interactifs des interfaces (fonctionnalité `rendu`) : champ de saisie, case à cocher, curseur, liste de
//! choix, onglets, panneau défilant. La logique (clic, glisser, clavier, focus) vient des widgets « headless » de Bevy
//! 0.20 (`bevy_ui_widgets`) ; ce module leur donne l'apparence MCF et traduit leurs événements en un seul message
//! [`ValeurUi`] pour le jeu.

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::{TabIndex, TabNavigationPlugin};
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{EditableText, EditableTextFilter, TextCursorStyle};
use bevy::ui::Checked;
use bevy::ui_widgets::{
    Activate, Button, Checkbox, ControlOrientation, ScrollArea, Scrollbar, ScrollbarThumb, Slider,
    SliderRange, SliderStep, SliderThumb, SliderValue, TextInput, TrackClick, ValueChange,
};

use crate::format::{Case, Choix, Curseur, Filtre, IdEntite, Onglets, Saisie};
use crate::rendu::{ElementUi, POLICE, couleur};

/// Valeur portée par un [`ValeurUi`].
#[derive(Debug, Clone, PartialEq)]
pub enum ValeurControle {
    /// Case à cocher.
    Booleen(bool),
    /// Curseur.
    Nombre(f32),
    /// Liste de choix ou onglets : indice et libellé.
    Choix {
        /// Indice de l'option.
        indice: usize,
        /// Libellé de l'option.
        texte: String,
    },
    /// Champ de saisie (Entrée).
    Texte(String),
}

/// Un contrôle a changé de valeur : **intention** du joueur, à valider par le jeu (et par le serveur pour tout effet
/// en réseau). Le texte d'une saisie est non fiable : le jeu le borne et le filtre avant tout usage.
#[derive(Message, Debug, Clone, PartialEq)]
pub struct ValeurUi {
    /// Action du contrôle (`options.volume`).
    pub action: String,
    /// Élément concerné.
    pub element: IdEntite,
    /// Nouvelle valeur.
    pub valeur: ValeurControle,
    /// Fin du geste (curseur relâché, Entrée…) ; `false` pendant un glisser de curseur.
    pub finale: bool,
}

/// Enregistre messages, observateurs et systèmes des contrôles.
pub(crate) fn installer(app: &mut App) {
    // Un clic dans un champ de saisie ne lui donne le clavier que par la navigation au clavier de Bevy (TabIndex).
    if !app.is_plugin_added::<TabNavigationPlugin>() {
        app.add_plugins(TabNavigationPlugin);
    }
    app.add_message::<ValeurUi>()
        .add_observer(case_change)
        .add_observer(curseur_change)
        .add_observer(activer_controle)
        .add_systems(Update, (cases, curseurs, survol_lignes, onglets, saisies));
}

const POIGNEE_MIN: f32 = 12.0;

/// Affiche ou cache un nœud (page d'onglets, liste déroulante). `Display::None` seul ne suffit pas : Bevy ne recalcule
/// plus la géométrie d'un nœud caché, et la détection du pointeur cliquait encore ses anciens rectangles. La
/// visibilité, elle, est respectée par la détection.
fn afficher(noeuds: &mut Query<&mut Node>, visibilites: &mut Query<&mut Visibility>, e: Entity, oui: bool) {
    let (d, v) = if oui {
        (Display::Flex, Visibility::Inherited)
    } else {
        (Display::None, Visibility::Hidden)
    };
    if let Ok(mut n) = noeuds.get_mut(e)
        && n.display != d
    {
        n.display = d;
    }
    if let Ok(mut vis) = visibilites.get_mut(e)
        && *vis != v
    {
        *vis = v;
    }
}

fn police(taille: f32, graisse: u16) -> TextFont {
    TextFont {
        font: FontSource::Handle(POLICE),
        font_size: FontSize::Px(taille),
        weight: FontWeight(graisse),
        ..default()
    }
}

fn etiquette(texte: &str, taille: f32, c: Color, graisse: u16) -> impl Bundle {
    (
        Text::new(texte),
        police(taille, graisse),
        TextColor(c),
        TextLayout::no_wrap(),
        Pickable::IGNORE,
    )
}

// ---------------------------------------------------------------------------------------------------------------
// Panneau défilant
// ---------------------------------------------------------------------------------------------------------------

/// Rend le nœud intérieur d'un panneau défilant (où vont les enfants) et ajoute la barre de défilement au panneau.
/// `interieur` porte déjà la disposition des enfants.
pub(crate) fn defilement(commands: &mut Commands, panneau: Entity, mut interieur: Node) -> Entity {
    interieur.position_type = PositionType::Absolute;
    interieur.left = px(0.0);
    interieur.top = px(0.0);
    interieur.right = px(0.0);
    interieur.bottom = px(0.0);
    interieur.overflow = Overflow::scroll_y();
    // Place pour la barre de défilement.
    interieur.padding.right = match interieur.padding.right {
        Val::Px(v) => px(v + 12.0),
        _ => px(12.0),
    };
    let contenu = commands.spawn((interieur, ScrollArea)).id();
    let barre = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: px(3.0),
                top: px(3.0),
                bottom: px(3.0),
                width: px(6.0),
                ..default()
            },
            Scrollbar::new(contenu, ControlOrientation::Vertical, 24.0),
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.06)),
        ))
        .with_child((
            ScrollbarThumb {
                border_radius: BorderRadius::all(px(3.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.35)),
        ))
        .id();
    commands.entity(panneau).add_children(&[contenu, barre]);
    contenu
}

// ---------------------------------------------------------------------------------------------------------------
// Champ de saisie
// ---------------------------------------------------------------------------------------------------------------

/// Champ de saisie : cadre, texte éditable, indice.
#[derive(Component, Debug, Clone)]
pub struct SaisieUi {
    /// Nœud éditable (`EditableText`) : sa valeur est le texte saisi.
    pub champ: Entity,
    indice: Entity,
    action: String,
    bordure: Color,
    focus: Color,
}

pub(crate) fn creer_saisie(
    commands: &mut Commands,
    base: impl Bundle,
    mut n: Node,
    s: &Saisie,
) -> (Entity, Entity) {
    n.border = UiRect::all(px(s.bordure));
    n.border_radius = BorderRadius::all(px(s.arrondi));
    n.padding = UiRect::horizontal(px(10.0));
    n.align_items = AlignItems::Center;
    n.overflow = Overflow::clip();
    let mut champ = commands.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        TextInput,
        TabIndex(0),
        EditableText {
            max_characters: Some(s.max_caracteres as usize),
            allow_newlines: false,
            ..EditableText::new(&s.valeur)
        },
        police(s.taille_texte, 450),
        TextColor(couleur(s.couleur_texte)),
        TextLayout::no_wrap(),
        TextCursorStyle {
            color: couleur(s.couleur_texte),
            ..default()
        },
    ));
    if s.filtre != Filtre::Tout {
        let f = s.filtre;
        champ.insert(EditableTextFilter::new(move |c| f.admet(c)));
    }
    let champ = champ.id();
    let mut c_indice = couleur(s.couleur_texte);
    c_indice.set_alpha(0.4);
    let indice = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(10.0),
                ..default()
            },
            etiquette(&s.indice, s.taille_texte, c_indice, 450),
        ))
        .id();
    let id = commands
        .spawn((
            base,
            n,
            BackgroundColor(couleur(s.fond)),
            BorderColor::all(couleur(s.couleur_bordure)),
            SaisieUi {
                champ,
                indice,
                action: s.action.clone(),
                bordure: couleur(s.couleur_bordure),
                focus: couleur(s.couleur_focus),
            },
        ))
        .add_children(&[indice, champ])
        .id();
    (id, champ)
}

/// Indice visible quand le champ est vide et n'a pas le clavier ; bordure de focus ; Entrée → [`ValeurUi`].
fn saisies(
    q: Query<(&SaisieUi, &ElementUi, Entity)>,
    champs: Query<&EditableText>,
    focus: Option<Res<InputFocus>>,
    clavier: Res<ButtonInput<KeyCode>>,
    mut visibilites: Query<&mut Visibility>,
    mut bordures: Query<&mut BorderColor>,
    mut valeurs: MessageWriter<ValeurUi>,
) {
    let focus = focus.and_then(|f| f.get());
    let entree = clavier.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]);
    for (s, e, entite) in &q {
        let Ok(texte) = champs.get(s.champ) else { continue };
        let a_focus = focus == Some(s.champ);
        let vide = texte.value().to_string().is_empty();
        let voulu = if vide && !a_focus {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Ok(mut v) = visibilites.get_mut(s.indice)
            && *v != voulu
        {
            *v = voulu;
        }
        let couleur_bord = if a_focus { s.focus } else { s.bordure };
        if let Ok(mut b) = bordures.get_mut(entite)
            && b.top != couleur_bord
        {
            *b = BorderColor::all(couleur_bord);
        }
        if a_focus && entree {
            valeurs.write(ValeurUi {
                action: s.action.clone(),
                element: e.id,
                valeur: ValeurControle::Texte(texte.value().to_string()),
                finale: true,
            });
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Case à cocher
// ---------------------------------------------------------------------------------------------------------------

/// Case à cocher : boîte, coche, libellé.
#[derive(Component, Debug, Clone)]
pub struct CaseUi {
    boite: Entity,
    coche: Entity,
    action: String,
    couleur: Color,
}

pub(crate) fn creer_case(
    commands: &mut Commands,
    base: impl Bundle,
    mut n: Node,
    c: &Case,
) -> (Entity, Entity) {
    n.align_items = AlignItems::Center;
    n.column_gap = px(10.0);
    let cote = (c.taille_texte * 1.1).clamp(14.0, 64.0);
    let coche = commands
        .spawn((
            Node {
                width: percent(60.0),
                height: percent(60.0),
                border_radius: BorderRadius::all(px(cote * 0.12)),
                ..default()
            },
            BackgroundColor(couleur(c.couleur)),
            if c.cochee {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
            Pickable::IGNORE,
        ))
        .id();
    let boite = commands
        .spawn((
            Node {
                width: px(cote),
                height: px(cote),
                flex_shrink: 0.0,
                border: UiRect::all(px(2.0)),
                border_radius: BorderRadius::all(px(cote * 0.2)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.5)),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.3)),
            Pickable::IGNORE,
        ))
        .add_child(coche)
        .id();
    let texte = commands
        .spawn(etiquette(&c.texte, c.taille_texte, couleur(c.couleur_texte), 450))
        .id();
    let mut e = commands.spawn((
        base,
        n,
        Checkbox,
        Hovered::default(),
        CaseUi {
            boite,
            coche,
            action: c.action.clone(),
            couleur: couleur(c.couleur),
        },
    ));
    if c.cochee {
        e.insert(Checked);
    }
    let id = e.add_children(&[boite, texte]).id();
    (id, texte)
}

fn case_change(
    ev: On<ValueChange<bool>>,
    q: Query<(&CaseUi, &ElementUi)>,
    mut commands: Commands,
    mut valeurs: MessageWriter<ValeurUi>,
) {
    let Ok((c, e)) = q.get(ev.source) else { return };
    if ev.value {
        commands.entity(ev.source).insert(Checked);
    } else {
        commands.entity(ev.source).remove::<Checked>();
    }
    valeurs.write(ValeurUi {
        action: c.action.clone(),
        element: e.id,
        valeur: ValeurControle::Booleen(ev.value),
        finale: true,
    });
}

/// Coche visible selon `Checked`, bordure plus vive au survol.
fn cases(
    q: Query<(Has<Checked>, &Hovered, &CaseUi)>,
    mut visibilites: Query<&mut Visibility>,
    mut bordures: Query<&mut BorderColor>,
) {
    for (cochee, survol, c) in &q {
        let voulu = if cochee {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Ok(mut v) = visibilites.get_mut(c.coche)
            && *v != voulu
        {
            *v = voulu;
        }
        let bord = if survol.get() || cochee {
            c.couleur
        } else {
            Color::srgba(1.0, 1.0, 1.0, 0.5)
        };
        if let Ok(mut b) = bordures.get_mut(c.boite)
            && b.top != bord
        {
            *b = BorderColor::all(bord);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Curseur
// ---------------------------------------------------------------------------------------------------------------

/// Curseur : rail, partie remplie, poignée.
#[derive(Component, Debug, Clone)]
pub struct CurseurUi {
    poignee: Entity,
    rempli: Entity,
    action: String,
    pas: f32,
}

pub(crate) fn creer_curseur(
    commands: &mut Commands,
    base: impl Bundle,
    mut n: Node,
    c: &Curseur,
    hauteur: f32,
) -> Entity {
    let poignee_cote = (hauteur * 0.8).clamp(POIGNEE_MIN, 48.0);
    n.align_items = AlignItems::Center;
    let rempli = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                top: px(0.0),
                bottom: px(0.0),
                width: percent(0.0),
                border_radius: BorderRadius::all(px(3.0)),
                ..default()
            },
            BackgroundColor(couleur(c.couleur)),
            Pickable::IGNORE,
        ))
        .id();
    let rail = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(poignee_cote / 2.0),
                right: px(poignee_cote / 2.0),
                height: px((poignee_cote * 0.3).max(4.0)),
                border_radius: BorderRadius::all(px(3.0)),
                ..default()
            },
            BackgroundColor(couleur(c.fond)),
            Pickable::IGNORE,
        ))
        .add_child(rempli)
        .id();
    let poignee = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: px(poignee_cote),
                height: px(poignee_cote),
                left: percent(0.0),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            SliderThumb,
            BackgroundColor(couleur(c.couleur_poignee)),
        ))
        .id();
    // Piste invisible raccourcie de la largeur de la poignée : la poignée se place en simple pourcentage.
    let piste = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                right: px(poignee_cote),
                top: px(0.0),
                bottom: px(0.0),
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .add_child(poignee)
        .id();
    let pas = if c.pas > 0.0 {
        c.pas
    } else {
        (c.max - c.min) / 100.0
    };
    commands
        .spawn((
            base,
            n,
            Slider {
                track_click: TrackClick::Snap,
                ..default()
            },
            SliderValue(c.valeur),
            SliderRange::new(c.min, c.max),
            SliderStep(pas),
            Hovered::default(),
            CurseurUi {
                poignee,
                rempli,
                action: c.action.clone(),
                pas: c.pas,
            },
        ))
        .add_children(&[rail, piste])
        .id()
}

fn curseur_change(
    ev: On<ValueChange<f32>>,
    q: Query<(&CurseurUi, &ElementUi, &SliderRange)>,
    mut commands: Commands,
    mut valeurs: MessageWriter<ValeurUi>,
) {
    let Ok((c, e, plage)) = q.get(ev.source) else {
        return;
    };
    let mut v = ev.value;
    if c.pas > 0.0 {
        v = plage.start() + ((v - plage.start()) / c.pas).round() * c.pas;
    }
    let v = v.clamp(plage.start(), plage.end());
    commands.entity(ev.source).insert(SliderValue(v));
    valeurs.write(ValeurUi {
        action: c.action.clone(),
        element: e.id,
        valeur: ValeurControle::Nombre(v),
        finale: ev.is_final,
    });
}

/// Place la poignée et la partie remplie selon la valeur.
fn curseurs(
    q: Query<(&SliderValue, &SliderRange, &CurseurUi), Changed<SliderValue>>,
    mut noeuds: Query<&mut Node>,
) {
    for (v, plage, c) in &q {
        let f = plage.thumb_position(v.0).clamp(0.0, 1.0) * 100.0;
        if let Ok(mut n) = noeuds.get_mut(c.poignee) {
            n.left = percent(f);
        }
        if let Ok(mut n) = noeuds.get_mut(c.rempli) {
            n.width = percent(f);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Liste de choix
// ---------------------------------------------------------------------------------------------------------------

/// Liste de choix : bouton qui affiche l'option choisie, liste déroulante.
#[derive(Component, Debug, Clone)]
pub struct ChoixUi {
    /// Options.
    pub options: Vec<String>,
    /// Option choisie.
    pub choisi: usize,
    ouvert: bool,
    liste: Entity,
    etiquette: Entity,
    action: String,
}

/// Ligne de la liste déroulante.
#[derive(Component, Debug, Clone)]
struct LigneChoix {
    choix: Entity,
    indice: usize,
}

/// Couleurs d'une ligne survolable (option, onglet).
#[derive(Component, Debug, Clone)]
struct Survolable {
    fond: Color,
    survol: Color,
}

pub(crate) fn creer_choix(
    commands: &mut Commands,
    base: impl Bundle,
    mut n: Node,
    c: &Choix,
    hauteur: f32,
) -> (Entity, Entity) {
    n.border_radius = BorderRadius::all(px(c.arrondi));
    n.padding = UiRect::horizontal(px(14.0));
    n.align_items = AlignItems::Center;
    n.justify_content = JustifyContent::SpaceBetween;
    let texte_c = couleur(c.couleur_texte);
    let choisi = (c.choisi as usize).min(c.options.len().saturating_sub(1));
    let etiquette_e = commands
        .spawn(etiquette(
            c.options.get(choisi).map_or("", String::as_str),
            c.taille_texte,
            texte_c,
            500,
        ))
        .id();
    // Chevron : coin d'un carré tourné de 45°.
    let cote = (c.taille_texte * 0.35).clamp(6.0, 20.0);
    let chevron = commands
        .spawn((
            Node {
                width: px(cote),
                height: px(cote),
                border: UiRect {
                    right: px(2.0),
                    bottom: px(2.0),
                    ..default()
                },
                margin: UiRect::bottom(px(cote * 0.4)),
                ..default()
            },
            BorderColor::all(texte_c),
            UiTransform {
                rotation: Rot2::degrees(45.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let liste = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: percent(100.0),
                left: px(0.0),
                right: px(0.0),
                margin: UiRect::top(px(4.0)),
                flex_direction: FlexDirection::Column,
                padding: UiRect::vertical(px(4.0)),
                border_radius: BorderRadius::all(px(c.arrondi)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(couleur(c.fond_liste)),
            GlobalZIndex(1_000),
            Visibility::Hidden,
        ))
        .id();
    let id = commands
        .spawn((
            base,
            n,
            Button,
            Hovered::default(),
            BackgroundColor(couleur(c.fond)),
            Survolable {
                fond: couleur(c.fond),
                survol: couleur(c.fond_survol),
            },
            ChoixUi {
                options: c.options.clone(),
                choisi,
                ouvert: false,
                liste,
                etiquette: etiquette_e,
                action: c.action.clone(),
            },
        ))
        .add_children(&[etiquette_e, chevron, liste])
        .id();
    for (i, o) in c.options.iter().enumerate() {
        let t = commands.spawn(etiquette(o, c.taille_texte, texte_c, 450)).id();
        let ligne = commands
            .spawn((
                Node {
                    height: px(hauteur.clamp(24.0, 120.0)),
                    padding: UiRect::horizontal(px(14.0)),
                    align_items: AlignItems::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                Button,
                Hovered::default(),
                BackgroundColor(Color::NONE),
                Survolable {
                    fond: Color::NONE,
                    survol: couleur(c.fond_survol),
                },
                LigneChoix { choix: id, indice: i },
            ))
            .add_child(t)
            .id();
        commands.entity(liste).add_child(ligne);
    }
    (id, etiquette_e)
}

fn survol_lignes(mut q: Query<(&Hovered, &Survolable, &mut BackgroundColor)>) {
    for (h, s, mut fond) in &mut q {
        let voulu = if h.get() { s.survol } else { s.fond };
        if fond.0 != voulu {
            fond.0 = voulu;
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Onglets
// ---------------------------------------------------------------------------------------------------------------

/// Groupe d'onglets.
#[derive(Component, Debug, Clone)]
pub struct OngletsUi {
    /// Titres.
    pub onglets: Vec<String>,
    /// Onglet affiché.
    pub choisi: usize,
    boutons: Vec<Entity>,
    action: String,
    fond: Color,
    actif: Color,
}

/// Pages (nœuds des enfants de l'élément, dans l'ordre), posées après l'instanciation des enfants.
#[derive(Component, Debug, Clone, Default)]
pub struct PagesOnglets(pub Vec<Entity>);

/// Titre d'onglet cliquable.
#[derive(Component, Debug, Clone)]
struct TitreOnglet {
    onglets: Entity,
    indice: usize,
}

/// Rend (nœud de l'élément, zone des pages).
pub(crate) fn creer_onglets(
    commands: &mut Commands,
    base: impl Bundle,
    mut n: Node,
    o: &Onglets,
) -> (Entity, Entity) {
    n.border_radius = BorderRadius::all(px(o.arrondi));
    n.overflow = Overflow::clip();
    let barre = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                right: px(0.0),
                top: px(0.0),
                height: px(o.hauteur_barre),
                ..default()
            },
            BackgroundColor(couleur(o.fond)),
        ))
        .id();
    let pages = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                right: px(0.0),
                top: px(o.hauteur_barre),
                bottom: px(0.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let id = commands
        .spawn((
            base,
            n,
            BackgroundColor(couleur(o.fond_page)),
            PagesOnglets::default(),
        ))
        .add_children(&[barre, pages])
        .id();
    let choisi = (o.choisi as usize).min(o.onglets.len().saturating_sub(1));
    let mut boutons = Vec::with_capacity(o.onglets.len());
    for (i, titre) in o.onglets.iter().enumerate() {
        let t = commands
            .spawn(etiquette(titre, o.taille_texte, couleur(o.couleur_texte), 600))
            .id();
        let b = commands
            .spawn((
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Button,
                Hovered::default(),
                BackgroundColor(Color::NONE),
                TitreOnglet {
                    onglets: id,
                    indice: i,
                },
            ))
            .add_child(t)
            .id();
        commands.entity(barre).add_child(b);
        boutons.push(b);
    }
    commands.entity(id).insert(OngletsUi {
        onglets: o.onglets.clone(),
        choisi,
        boutons,
        action: o.action.clone(),
        fond: couleur(o.fond),
        actif: couleur(o.fond_actif),
    });
    (id, pages)
}

/// N'affiche que la page de l'onglet choisi ; titre actif coloré, survol éclairci.
fn onglets(
    q: Query<(&OngletsUi, &PagesOnglets)>,
    titres: Query<&Hovered, With<TitreOnglet>>,
    mut noeuds: Query<&mut Node>,
    mut visibilites: Query<&mut Visibility>,
    mut fonds: Query<&mut BackgroundColor>,
) {
    for (o, pages) in &q {
        for (i, &p) in pages.0.iter().enumerate() {
            afficher(&mut noeuds, &mut visibilites, p, i == o.choisi);
        }
        for (i, &b) in o.boutons.iter().enumerate() {
            let survol = titres.get(b).is_ok_and(Hovered::get);
            let voulu = if i == o.choisi {
                o.actif
            } else if survol {
                o.fond.lighter(0.06)
            } else {
                Color::NONE
            };
            if let Ok(mut f) = fonds.get_mut(b)
                && f.0 != voulu
            {
                f.0 = voulu;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Clics : liste de choix et onglets
// ---------------------------------------------------------------------------------------------------------------

fn activer_controle(
    ev: On<Activate>,
    mut choix: Query<(&mut ChoixUi, &ElementUi)>,
    lignes: Query<&LigneChoix>,
    mut groupes: Query<(&mut OngletsUi, &ElementUi)>,
    titres: Query<&TitreOnglet>,
    mut noeuds: Query<&mut Node>,
    mut visibilites: Query<&mut Visibility>,
    mut textes: Query<&mut Text>,
    mut valeurs: MessageWriter<ValeurUi>,
) {
    let cible = ev.entity;
    if let Ok((mut c, _)) = choix.get_mut(cible) {
        // Ouvrir / fermer la liste.
        c.ouvert = !c.ouvert;
        afficher(&mut noeuds, &mut visibilites, c.liste, c.ouvert);
    } else if let Ok(l) = lignes.get(cible)
        && let Ok((mut c, e)) = choix.get_mut(l.choix)
    {
        c.choisi = l.indice;
        c.ouvert = false;
        afficher(&mut noeuds, &mut visibilites, c.liste, false);
        let texte = c.options.get(l.indice).cloned().unwrap_or_default();
        if let Ok(mut t) = textes.get_mut(c.etiquette) {
            t.0.clone_from(&texte);
        }
        valeurs.write(ValeurUi {
            action: c.action.clone(),
            element: e.id,
            valeur: ValeurControle::Choix {
                indice: l.indice,
                texte,
            },
            finale: true,
        });
    } else if let Ok(t) = titres.get(cible)
        && let Ok((mut o, e)) = groupes.get_mut(t.onglets)
        && o.choisi != t.indice
    {
        o.choisi = t.indice;
        valeurs.write(ValeurUi {
            action: o.action.clone(),
            element: e.id,
            valeur: ValeurControle::Choix {
                indice: t.indice,
                texte: o.onglets.get(t.indice).cloned().unwrap_or_default(),
            },
            finale: true,
        });
    }
}

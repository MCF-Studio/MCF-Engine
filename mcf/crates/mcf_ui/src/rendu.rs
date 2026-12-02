//! Instanciation d'une [`Interface`] en nœuds `bevy_ui`, partagée par le jeu et l'éditeur (ce que l'éditeur montre
//! est ce que le jeu affiche).
//!
//! - [`instancier`] crée une racine plein écran ([`InterfaceUi`]) et un nœud par élément ([`ElementUi`]).
//! - [`McfUiPlugin`] : couleurs de survol / appui des boutons, message [`ActionUi`] au clic (widget `Button` de Bevy), barres
//!   ([`ValeurBarre`]), mise à l'échelle de la fenêtre ([`EchelleAuto`]).
//! - Les images viennent de [`ImagesUi`] (nom → `Handle<Image>`), remplie par l'hôte : le fichier ne donne qu'un nom.

use std::collections::HashMap;

use bevy::asset::uuid_handle;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::{Activate, Button};
use bevy::window::PrimaryWindow;

use crate::format::{
    Alignement, AlignementTexte, Contenu, Couleur, Disposition, Element, IdEntite, Interface, Sens, Vertical,
};

/// Couleur Bevy d'une couleur du format.
pub fn couleur(c: Couleur) -> Color {
    Color::srgba(c[0], c[1], c[2], c[3])
}

/// Police des interfaces : Mona Sans (SIL OFL 1.1, `polices/MonaSans-OFL.txt`), embarquée pour que le jeu et
/// l'éditeur affichent exactement le même texte, accents compris (la police par défaut de Bevy n'en a pas).
pub const POLICE: Handle<Font> = uuid_handle!("6f1d2c4e-8a3b-4b7e-9c51-2e0f7a9d4c13");

/// Graisse d'un texte normal, d'un texte gras et d'une étiquette de bouton.
const NORMAL: FontWeight = FontWeight(450);
const GRAS: FontWeight = FontWeight(750);
const BOUTON: FontWeight = FontWeight(600);

/// Couleur d'une image absente (repère visible, comme les modèles manquants des scènes).
const MANQUANT: Color = Color::srgba(1.0, 0.0, 1.0, 0.45);

/// Plugin d'exécution des interfaces.
pub struct McfUiPlugin;

impl Plugin for McfUiPlugin {
    fn build(&self, app: &mut App) {
        // Handle fixe (UUID) : l'insertion ne peut pas échouer sur une génération périmée.
        let _ = app.world_mut().resource_mut::<Assets<Font>>().insert(
            &POLICE,
            Font::from_bytes(include_bytes!("../polices/MonaSans-VariableFont.ttf").to_vec()),
        );
        crate::controles::installer(app);
        app.add_message::<ActionUi>()
            .init_resource::<ImagesUi>()
            .add_observer(activer)
            .add_systems(Update, (boutons, barres, echelle_auto));
    }
}

/// Un bouton a été cliqué : **intention** du joueur, jamais une autorisation (le serveur valide tout effet).
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct ActionUi {
    /// Nom de l'action (`menu.jouer`).
    pub action: String,
    /// Élément cliqué.
    pub element: IdEntite,
}

/// Images disponibles pour les interfaces : nom (`logo.png`) → image. Un nom absent s'affiche en magenta.
#[derive(Resource, Default, Debug, Clone)]
pub struct ImagesUi(pub HashMap<String, Handle<Image>>);

/// Mise à l'échelle automatique : `UiScale` = hauteur de la fenêtre principale / `hauteur_reference` (l'interface
/// garde ses proportions verticales, les ancres absorbent les écarts de largeur). Ressource facultative.
#[derive(Resource, Debug, Clone, Copy)]
pub struct EchelleAuto {
    /// Hauteur de référence des interfaces (px), en général `Interface::reference[1]`.
    pub hauteur_reference: f32,
}

/// Racine d'une interface instanciée, avec l'index de ses éléments.
#[derive(Component, Debug, Default, Clone)]
pub struct InterfaceUi {
    /// Élément → nœud.
    pub ids: HashMap<IdEntite, Entity>,
    /// Nom d'élément → nœud (le premier élément de ce nom).
    pub noms: HashMap<String, Entity>,
    /// Élément texte, bouton, case, liste de choix → nœud qui porte le `Text` ; saisie → nœud `EditableText`.
    pub textes: HashMap<IdEntite, Entity>,
    noms_ids: HashMap<String, IdEntite>,
    /// Élément → nœud où vont ses enfants (zone défilante d'un panneau, pages d'onglets ; sinon lui-même).
    conteneurs: HashMap<IdEntite, Entity>,
}

impl InterfaceUi {
    /// Nœud d'un élément par son nom.
    pub fn element(&self, nom: &str) -> Option<Entity> {
        self.noms.get(nom).copied()
    }

    /// Nœud `Text` d'un élément texte ou bouton, par son nom (pour changer le texte en jeu).
    pub fn texte(&self, nom: &str) -> Option<Entity> {
        self.noms_ids.get(nom).and_then(|id| self.textes.get(id)).copied()
    }
}

/// Élément d'une interface instanciée.
#[derive(Component, Debug, Clone)]
pub struct ElementUi {
    /// Identifiant dans le fichier.
    pub id: IdEntite,
    /// Nom dans le fichier.
    pub nom: String,
}

/// Bouton : action et couleurs selon l'état.
#[derive(Component, Debug, Clone)]
pub struct BoutonUi {
    /// Action envoyée au clic.
    pub action: String,
    /// Fond au repos.
    pub fond: Color,
    /// Fond au survol.
    pub survol: Color,
    /// Fond pendant l'appui.
    pub appui: Color,
}

/// Valeur d'une barre dans [0, 1] : la modifier met à jour le remplissage.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct ValeurBarre(pub f32);

/// Remplissage d'une barre (nœud enfant).
#[derive(Component, Debug, Clone, Copy)]
pub struct BarreUi {
    /// Nœud de remplissage.
    pub remplissage: Entity,
    /// Sens de remplissage.
    pub sens: Sens,
}

/// Disposition du parent d'un élément : `None` pour la racine.
fn noeud(e: &Element, parent: Option<Disposition>) -> Node {
    let mut n = Node::default();
    if let Some([g, h, d, b]) = e.remplir {
        n.position_type = PositionType::Absolute;
        n.left = px(g);
        n.top = px(h);
        n.right = px(d);
        n.bottom = px(b);
    } else if matches!(parent, Some(Disposition::Colonne | Disposition::Ligne)) {
        // Placé par le panneau : seule la taille compte.
        n.width = px(e.taille[0]);
        n.height = px(e.taille[1]);
        n.flex_shrink = 0.0;
    } else {
        // Le point `ancre` de l'élément est posé sur le point `ancre` du parent, puis décalé de `position`.
        let [ax, ay] = e.ancre;
        let [l, h] = e.taille;
        n.position_type = PositionType::Absolute;
        n.left = percent(ax * 100.0);
        n.top = percent(ay * 100.0);
        n.margin.left = px(e.position[0] - ax * l);
        n.margin.top = px(e.position[1] - ay * h);
        n.width = px(l);
        n.height = px(h);
    }
    n
}

fn alignement_flex(a: Alignement) -> AlignItems {
    match a {
        Alignement::Debut => AlignItems::FlexStart,
        Alignement::Centre => AlignItems::Center,
        Alignement::Fin => AlignItems::FlexEnd,
    }
}

/// Crée l'interface sous une racine plein écran et la rend. `camera` : caméra cible (`UiTargetCamera`), sinon la
/// caméra d'interface par défaut. L'interface doit être validée (elle l'est si elle vient de `Projet::lire`).
pub fn instancier(
    commands: &mut Commands,
    interface: &Interface,
    images: &ImagesUi,
    camera: Option<Entity>,
) -> Entity {
    let racine = commands
        .spawn((
            Name::new(format!("interface : {}", interface.nom)),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100.0),
                height: percent(100.0),
                ..default()
            },
            Pickable::IGNORE,
            // Groupe de navigation au clavier (Tab) : nécessaire pour qu'un clic donne le clavier à un champ.
            TabGroup::new(0),
        ))
        .id();
    if let Some(c) = camera {
        commands.entity(racine).insert(UiTargetCamera(c));
    }
    let mut index = InterfaceUi::default();
    let dispositions: HashMap<IdEntite, Disposition> = interface
        .elements
        .iter()
        .filter_map(|e| match &e.contenu {
            Contenu::Panneau(p) => Some((e.id, p.disposition)),
            _ => None,
        })
        .collect();
    let ordre = interface.ordre_parents_dabord().unwrap_or_default();
    for i in ordre {
        let e = &interface.elements[i];
        let parent_entite = e
            .parent
            .and_then(|p| index.conteneurs.get(&p).copied())
            .unwrap_or(racine);
        let disposition = e
            .parent
            .map(|p| dispositions.get(&p).copied().unwrap_or_default());
        let (entite, texte, conteneur) = creer_element(commands, e, disposition, images);
        commands.entity(parent_entite).add_child(entite);
        index.ids.insert(e.id, entite);
        index.conteneurs.insert(e.id, conteneur);
        index.noms.entry(e.nom.clone()).or_insert(entite);
        index.noms_ids.entry(e.nom.clone()).or_insert(e.id);
        if let Some(t) = texte {
            index.textes.insert(e.id, t);
        }
    }
    // Onglets : leurs enfants, dans l'ordre, sont les pages.
    for e in &interface.elements {
        if matches!(e.contenu, Contenu::Onglets(_))
            && let Some(&o) = index.ids.get(&e.id)
        {
            let pages = interface
                .enfants(Some(e.id))
                .filter_map(|p| index.ids.get(&p.id).copied())
                .collect();
            commands.entity(o).insert(crate::controles::PagesOnglets(pages));
        }
    }
    commands.entity(racine).insert(index);
    racine
}

/// Crée le nœud d'un élément (et ses enfants techniques : texte, remplissage). Rend le nœud et celui du texte.
fn creer_element(
    commands: &mut Commands,
    e: &Element,
    parent: Option<Disposition>,
    images: &ImagesUi,
) -> (Entity, Option<Entity>, Entity) {
    let mut n = noeud(e, parent);
    let visibilite = if e.visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let base = (
        Name::new(e.nom.clone()),
        ElementUi {
            id: e.id,
            nom: e.nom.clone(),
        },
        visibilite,
    );
    match &e.contenu {
        Contenu::Panneau(p) => {
            n.border = UiRect::all(px(p.bordure));
            n.border_radius = BorderRadius::all(px(p.arrondi));
            match p.disposition {
                Disposition::Libre => {}
                Disposition::Colonne | Disposition::Ligne => {
                    n.flex_direction = if p.disposition == Disposition::Colonne {
                        FlexDirection::Column
                    } else {
                        FlexDirection::Row
                    };
                    n.row_gap = px(p.ecart);
                    n.column_gap = px(p.ecart);
                    n.padding = UiRect::all(px(p.marge_interne));
                    n.align_items = alignement_flex(p.alignement);
                }
            }
            if p.defilement {
                // Cadre (fond, bordure) + zone intérieure défilante qui porte la disposition des enfants.
                let mut interieur = Node {
                    flex_direction: n.flex_direction,
                    row_gap: n.row_gap,
                    column_gap: n.column_gap,
                    padding: n.padding,
                    align_items: n.align_items,
                    ..default()
                };
                if p.disposition == Disposition::Libre {
                    interieur.flex_direction = FlexDirection::Column;
                }
                n.padding = UiRect::default();
                n.overflow = Overflow::clip();
                let id = commands
                    .spawn((
                        base,
                        n,
                        BackgroundColor(couleur(p.fond)),
                        BorderColor::all(couleur(p.couleur_bordure)),
                    ))
                    .id();
                let conteneur = crate::controles::defilement(commands, id, interieur);
                return (id, None, conteneur);
            }
            let id = commands
                .spawn((
                    base,
                    n,
                    BackgroundColor(couleur(p.fond)),
                    BorderColor::all(couleur(p.couleur_bordure)),
                ))
                .id();
            (id, None, id)
        }
        Contenu::Texte(t) => {
            n.justify_content = match t.alignement {
                AlignementTexte::Gauche => JustifyContent::FlexStart,
                AlignementTexte::Centre => JustifyContent::Center,
                AlignementTexte::Droite => JustifyContent::FlexEnd,
            };
            n.align_items = match t.vertical {
                Vertical::Haut => AlignItems::FlexStart,
                Vertical::Centre => AlignItems::Center,
                Vertical::Bas => AlignItems::FlexEnd,
            };
            let justify = match t.alignement {
                AlignementTexte::Gauche => Justify::Left,
                AlignementTexte::Centre => Justify::Center,
                AlignementTexte::Droite => Justify::Right,
            };
            let id = commands.spawn((base, n, Pickable::IGNORE)).id();
            let texte = commands
                .spawn((
                    Node {
                        max_width: percent(100.0),
                        ..default()
                    },
                    Text::new(t.texte.clone()),
                    TextFont {
                        font: FontSource::Handle(POLICE),
                        font_size: FontSize::Px(t.taille),
                        weight: if t.gras { GRAS } else { NORMAL },
                        ..default()
                    },
                    TextColor(couleur(t.couleur)),
                    TextLayout::justify(justify),
                    Pickable::IGNORE,
                ))
                .id();
            commands.entity(id).add_child(texte);
            (id, Some(texte), id)
        }
        Contenu::Bouton(b) => {
            n.border = UiRect::all(px(b.bordure));
            n.border_radius = BorderRadius::all(px(b.arrondi));
            n.justify_content = JustifyContent::Center;
            n.align_items = AlignItems::Center;
            let id = commands
                .spawn((
                    base,
                    n,
                    Button,
                    Hovered::default(),
                    BackgroundColor(couleur(b.fond)),
                    BorderColor::all(couleur(b.couleur_bordure)),
                    BoutonUi {
                        action: b.action.clone(),
                        fond: couleur(b.fond),
                        survol: couleur(b.fond_survol),
                        appui: couleur(b.fond_appui),
                    },
                ))
                .id();
            let texte = commands
                .spawn((
                    Text::new(b.texte.clone()),
                    TextFont {
                        font: FontSource::Handle(POLICE),
                        font_size: FontSize::Px(b.taille_texte),
                        weight: BOUTON,
                        ..default()
                    },
                    TextColor(couleur(b.couleur_texte)),
                    TextLayout::justify(Justify::Center),
                    Pickable::IGNORE,
                ))
                .id();
            commands.entity(id).add_child(texte);
            (id, Some(texte), id)
        }
        Contenu::Image(im) => {
            let id = match images.0.get(&im.image) {
                Some(h) => commands
                    .spawn((
                        base,
                        n,
                        ImageNode {
                            image: h.clone(),
                            color: couleur(im.teinte),
                            ..default()
                        },
                    ))
                    .id(),
                None => commands.spawn((base, n, BackgroundColor(MANQUANT))).id(),
            };
            (id, None, id)
        }
        Contenu::Saisie(s) => {
            let (id, champ) = crate::controles::creer_saisie(commands, base, n, s);
            (id, Some(champ), id)
        }
        Contenu::Case(c) => {
            let (id, texte) = crate::controles::creer_case(commands, base, n, c);
            (id, Some(texte), id)
        }
        Contenu::Curseur(c) => {
            let id = crate::controles::creer_curseur(commands, base, n, c, e.taille[1]);
            (id, None, id)
        }
        Contenu::Choix(c) => {
            let (id, texte) = crate::controles::creer_choix(commands, base, n, c, e.taille[1]);
            (id, Some(texte), id)
        }
        Contenu::Onglets(o) => {
            let (id, pages) = crate::controles::creer_onglets(commands, base, n, o);
            (id, None, pages)
        }
        Contenu::Barre(b) => {
            n.border_radius = BorderRadius::all(px(b.arrondi));
            n.overflow = Overflow::clip();
            let remplissage = commands
                .spawn((
                    Node {
                        border_radius: BorderRadius::all(px(b.arrondi)),
                        ..noeud_remplissage(b.sens, b.valeur)
                    },
                    BackgroundColor(couleur(b.couleur)),
                    Pickable::IGNORE,
                ))
                .id();
            let id = commands
                .spawn((
                    base,
                    n,
                    BackgroundColor(couleur(b.fond)),
                    ValeurBarre(b.valeur),
                    BarreUi {
                        remplissage,
                        sens: b.sens,
                    },
                ))
                .add_child(remplissage)
                .id();
            (id, None, id)
        }
    }
}

/// Nœud de remplissage d'une barre pour une valeur.
fn noeud_remplissage(sens: Sens, valeur: f32) -> Node {
    let v = percent(valeur.clamp(0.0, 1.0) * 100.0);
    let mut n = Node {
        position_type: PositionType::Absolute,
        ..default()
    };
    match sens {
        Sens::Droite | Sens::Gauche => {
            n.top = px(0.0);
            n.bottom = px(0.0);
            n.width = v;
            if sens == Sens::Droite {
                n.left = px(0.0);
            } else {
                n.right = px(0.0);
            }
        }
        Sens::Haut | Sens::Bas => {
            n.left = px(0.0);
            n.right = px(0.0);
            n.height = v;
            if sens == Sens::Haut {
                n.bottom = px(0.0);
            } else {
                n.top = px(0.0);
            }
        }
    }
    n
}

/// Couleur des boutons selon l'état (survol, appui). Peu de boutons à l'écran : parcours complet, écriture seulement
/// si la couleur change.
fn boutons(mut q: Query<(Has<Pressed>, &Hovered, &BoutonUi, &mut BackgroundColor)>) {
    for (appuye, survol, b, mut fond) in &mut q {
        let voulu = if appuye {
            b.appui
        } else if survol.get() {
            b.survol
        } else {
            b.fond
        };
        if fond.0 != voulu {
            fond.0 = voulu;
        }
    }
}

/// Clic complet (appui puis relâchement sur le bouton, ou Entrée / Espace au clavier) : [`ActionUi`].
fn activer(ev: On<Activate>, q: Query<(&BoutonUi, &ElementUi)>, mut actions: MessageWriter<ActionUi>) {
    if let Ok((b, e)) = q.get(ev.entity) {
        actions.write(ActionUi {
            action: b.action.clone(),
            element: e.id,
        });
    }
}

/// Met à jour le remplissage des barres dont la valeur a changé.
fn barres(q: Query<(&ValeurBarre, &BarreUi), Changed<ValeurBarre>>, mut noeuds: Query<&mut Node>) {
    for (v, b) in &q {
        if let Ok(mut n) = noeuds.get_mut(b.remplissage) {
            let neuf = noeud_remplissage(b.sens, v.0);
            n.width = neuf.width;
            n.height = neuf.height;
        }
    }
}

/// `UiScale` suivant la hauteur de la fenêtre si [`EchelleAuto`] est présente.
fn echelle_auto(
    echelle: Option<Res<EchelleAuto>>,
    fenetre: Query<&Window, With<PrimaryWindow>>,
    mut ui_scale: ResMut<UiScale>,
) {
    let (Some(e), Ok(f)) = (echelle, fenetre.single()) else {
        return;
    };
    if e.hauteur_reference > 0.0 && f.height() > 0.0 {
        let s = f.height() / e.hauteur_reference;
        if (ui_scale.0 - s).abs() > 1.0e-4 {
            ui_scale.0 = s;
        }
    }
}

//! Calques de l'éditeur (lot S1, `mcf/docs/calques-editeur.md`) : par catégorie, un œil Plan, un œil 3D et un
//! cadenas. État local à la session : rien dans la carte, rien sur le disque, rien sur le réseau.

use bevy::{camera::visibility::RenderLayers, prelude::*};
use bevy_egui::egui;

use super::{Selection, camera::Vue};

/// Catégorie d'éléments de la carte, dans l'ordre du panneau Affichage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Categorie {
    /// Tronçons de route et leurs poignées.
    Routes,
    /// Lignes électriques.
    ReseauElectrique,
    /// Bâtiments (blocs et modèles).
    Bati,
    /// Objets de décor.
    Decor,
    /// Quartiers et zones libres.
    Quartiers,
    /// Rivières et grottes.
    Rivieres,
    /// Marqueurs nommés.
    Marqueurs,
    /// Peinture du sol (outil Pinceau).
    PeintureSol,
}

impl Categorie {
    /// Toutes les catégories, dans l'ordre du panneau.
    pub const TOUTES: [Categorie; 8] = [
        Categorie::Routes,
        Categorie::ReseauElectrique,
        Categorie::Bati,
        Categorie::Decor,
        Categorie::Quartiers,
        Categorie::Rivieres,
        Categorie::Marqueurs,
        Categorie::PeintureSol,
    ];

    fn indice(self) -> usize {
        self as usize
    }

    /// Nom affiché dans le panneau.
    pub fn nom(self) -> &'static str {
        match self {
            Categorie::Routes => "Routes",
            Categorie::ReseauElectrique => "Réseau électrique",
            Categorie::Bati => "Bâti",
            Categorie::Decor => "Décor",
            Categorie::Quartiers => "Quartiers",
            Categorie::Rivieres => "Rivières et grottes",
            Categorie::Marqueurs => "Marqueurs",
            Categorie::PeintureSol => "Peinture du sol",
        }
    }

    /// Catégorie d'une sélection (`None` : rien de sélectionné).
    pub fn de(selection: &Selection) -> Option<Categorie> {
        Some(match selection {
            Selection::Rien => return None,
            Selection::Batiments(_) => Categorie::Bati,
            Selection::Troncon(_) => Categorie::Routes,
            Selection::Quartier(_) => Categorie::Quartiers,
            Selection::LigneElectrique(_) => Categorie::ReseauElectrique,
            Selection::Objets(_) | Selection::Plante(_) => Categorie::Decor,
            Selection::Marqueur(_) => Categorie::Marqueurs,
            Selection::Riviere(_) | Selection::Grotte(_) => Categorie::Rivieres,
        })
    }
}

const N: usize = Categorie::TOUTES.len();

/// Yeux et cadenas de chaque catégorie. Au lancement : tout visible, rien verrouillé (pas enregistré en S1).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Calques {
    plan: [bool; N],
    trois_d: [bool; N],
    verrou: [bool; N],
}

impl Default for Calques {
    fn default() -> Self {
        Self {
            plan: [true; N],
            trois_d: [true; N],
            verrou: [false; N],
        }
    }
}

impl Calques {
    /// La catégorie est dessinée dans cette vue.
    pub fn visible(&self, c: Categorie, vue: Vue) -> bool {
        match vue {
            Vue::Plan => self.plan[c.indice()],
            Vue::Perspective => self.trois_d[c.indice()],
        }
    }

    /// Cadenas fermé.
    pub fn verrouillee(&self, c: Categorie) -> bool {
        self.verrou[c.indice()]
    }

    /// Cadenas ouvert **et** œil ouvert dans la vue du clic. Sans vue connue (clic hors des vues) : cadenas ouvert et
    /// visible dans au moins une vue.
    pub fn selectionnable(&self, c: Categorie, vue: Option<Vue>) -> bool {
        !self.verrouillee(c)
            && match vue {
                Some(v) => self.visible(c, v),
                None => self.visible(c, Vue::Plan) || self.visible(c, Vue::Perspective),
            }
    }

    /// Filtre de sélection figé pour un clic dans `vue`.
    pub fn filtre(&self, vue: Option<Vue>) -> Filtre {
        Filtre(Categorie::TOUTES.map(|c| self.selectionnable(c, vue)))
    }

    /// Pour les tests des autres modules : pose le cadenas de `c`.
    #[cfg(test)]
    pub fn verrouiller(&mut self, c: Categorie) {
        self.verrou[c.indice()] = true;
    }

    /// Pour les tests des autres modules : ferme l'œil de `c` dans `vue`.
    #[cfg(test)]
    pub fn cacher(&mut self, c: Categorie, vue: Vue) {
        match vue {
            Vue::Plan => self.plan[c.indice()] = false,
            Vue::Perspective => self.trois_d[c.indice()] = false,
        }
    }

    /// Une catégorie est cachée ou verrouillée (point sur le bouton Affichage).
    pub fn restreint(&self) -> bool {
        *self != Self::default()
    }

    /// Couches de rendu d'une entité de la catégorie `c` posée sur `couche`.
    pub fn couches(&self, c: Categorie, couche: usize) -> RenderLayers {
        let vue = if couche == super::COUCHE_PLAN {
            Vue::Plan
        } else {
            Vue::Perspective
        };
        if self.visible(c, vue) {
            RenderLayers::layer(couche)
        } else {
            RenderLayers::none()
        }
    }

    /// Lignes du panneau Affichage : une par catégorie (œil Plan, œil 3D, cadenas), puis « tout afficher ».
    pub fn lignes(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.label("Calques : œil Plan, œil 3D, cadenas (le cadenas empêche la sélection).");
        egui::Grid::new("calques")
            .num_columns(4)
            .striped(true)
            .show(ui, |ui| {
                ui.label("");
                ui.label("Plan");
                ui.label("3D");
                ui.label(crate::icones::CADENAS);
                ui.end_row();
                for c in Categorie::TOUTES {
                    let i = c.indice();
                    ui.label(c.nom());
                    ui.checkbox(&mut self.plan[i], "")
                        .on_hover_text(format!("{} visibles dans le Plan", c.nom()));
                    ui.checkbox(&mut self.trois_d[i], "")
                        .on_hover_text(format!("{} visibles en 3D", c.nom()));
                    ui.checkbox(&mut self.verrou[i], "")
                        .on_hover_text(format!("{} verrouillés : ils ne se sélectionnent plus", c.nom()));
                    ui.end_row();
                }
            });
        if ui
            .add_enabled(
                self.restreint(),
                egui::Button::new("Tout afficher, tout déverrouiller"),
            )
            .clicked()
        {
            *self = Self::default();
        }
    }
}

/// Catégories sélectionnables pour un clic donné (copie : elle passe dans les fonctions de sélection sans emprunt).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filtre([bool; N]);

impl Filtre {
    /// Tout sélectionnable (tests).
    #[cfg(test)]
    pub const TOUT: Filtre = Filtre([true; N]);

    /// La catégorie `c` se sélectionne.
    pub fn ok(self, c: Categorie) -> bool {
        self.0[c.indice()]
    }
}

/// Entité affichée d'une catégorie, posée sur `couche` (`COUCHE_PLAN` ou `COUCHE_3D`) à côté de son `RenderLayers`.
#[derive(Component, Debug, Clone, Copy)]
pub struct Calque {
    /// Catégorie de l'entité.
    pub categorie: Categorie,
    /// Couche de rendu quand l'œil est ouvert.
    pub couche: usize,
}

impl Calque {
    /// Calque d'une entité de `categorie` posée sur `couche`.
    pub fn new(categorie: Categorie, couche: usize) -> Self {
        Self { categorie, couche }
    }
}

/// Ressource `Calques` et application des yeux aux entités.
pub struct CalquesPlugin;

impl Plugin for CalquesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Calques>()
            .add_systems(Update, appliquer.in_set(crate::moteur::CARTE));
    }
}

/// Remet `RenderLayers` des entités `Calque` : toutes quand `Calques` change, sinon les nouvelles seulement. Ne touche
/// pas `Visibility` (pilotée par les portées et `VisibilityRange`).
/// Les plantes de la nature (`mcf_monde::rendu::nature::PlanteNature`, posées hors de l'éditeur) sont du Décor de la
/// vue 3D.
fn appliquer(
    calques: Res<Calques>,
    mut entites: Query<(Ref<Calque>, &mut RenderLayers)>,
    mut plantes: Query<(Ref<mcf_monde::rendu::PlanteNature>, &mut RenderLayers), Without<Calque>>,
) {
    let tout = calques.is_changed();
    for (calque, mut couches) in &mut entites {
        if !tout && !calque.is_added() {
            continue;
        }
        let voulu = calques.couches(calque.categorie, calque.couche);
        if *couches != voulu {
            *couches = voulu;
        }
    }
    let voulu = calques.couches(Categorie::Decor, super::COUCHE_3D);
    for (plante, mut couches) in &mut plantes {
        if (tout || plante.is_added()) && *couches != voulu {
            *couches = voulu.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn au_lancement_tout_est_visible_et_selectionnable() {
        let c = Calques::default();
        assert!(!c.restreint());
        for cat in Categorie::TOUTES {
            for vue in [Some(Vue::Plan), Some(Vue::Perspective), None] {
                assert!(c.selectionnable(cat, vue));
            }
        }
        assert_eq!(c.filtre(Some(Vue::Plan)), Filtre::TOUT);
    }

    #[test]
    fn cadenas_bloque_les_deux_vues() {
        let mut c = Calques::default();
        c.verrou[Categorie::Bati.indice()] = true;
        assert!(c.restreint());
        assert!(!c.selectionnable(Categorie::Bati, Some(Vue::Plan)));
        assert!(!c.selectionnable(Categorie::Bati, Some(Vue::Perspective)));
        assert!(!c.selectionnable(Categorie::Bati, None));
        assert!(c.selectionnable(Categorie::Decor, Some(Vue::Plan)));
        assert!(c.visible(Categorie::Bati, Vue::Plan), "le cadenas ne cache rien");
    }

    #[test]
    fn oeil_ferme_bloque_seulement_sa_vue() {
        let mut c = Calques::default();
        c.plan[Categorie::Decor.indice()] = false;
        assert!(!c.selectionnable(Categorie::Decor, Some(Vue::Plan)));
        assert!(c.selectionnable(Categorie::Decor, Some(Vue::Perspective)));
        assert!(c.selectionnable(Categorie::Decor, None));
        c.trois_d[Categorie::Decor.indice()] = false;
        assert!(!c.selectionnable(Categorie::Decor, None));
        let f = c.filtre(Some(Vue::Perspective));
        assert!(!f.ok(Categorie::Decor));
        assert!(f.ok(Categorie::Bati));
    }

    #[test]
    fn couches_suivent_l_oeil_de_la_vue() {
        let mut c = Calques::default();
        c.trois_d[Categorie::Bati.indice()] = false;
        let plan = super::super::COUCHE_PLAN;
        let d3 = super::super::COUCHE_3D;
        assert_eq!(c.couches(Categorie::Bati, plan), RenderLayers::layer(plan));
        assert_eq!(c.couches(Categorie::Bati, d3), RenderLayers::none());
        assert_eq!(c.couches(Categorie::Decor, d3), RenderLayers::layer(d3));
    }

    #[test]
    fn categorie_de_chaque_selection() {
        assert_eq!(Categorie::de(&Selection::Rien), None);
        assert_eq!(Categorie::de(&Selection::Objets(vec![])), Some(Categorie::Decor));
        assert_eq!(
            Categorie::de(&Selection::Batiments(vec![])),
            Some(Categorie::Bati)
        );
    }
}

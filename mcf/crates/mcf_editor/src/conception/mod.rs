//! Conception de carte 2D ↔ 3D (spec `docs/SPEC_CONCEPTION_CARTE_2D_3D.md`).
//!
//! Un seul document (`mcf_carte::Carte`), une seule scène Bevy, deux caméras : la vue **Plan** (orthographique
//! verticale) et la vue **3D**. Toute la géométrie vient de `mcf_carte` / `mcf_geo` ; les deux vues affichent les
//! mêmes maillages, seul le style change (couche de rendu « plan » à aplats, couche « 3D » éclairée). egui ne dessine
//! aucune géométrie de carte : seulement les panneaux.

mod accroche;
mod affichage;
pub mod bibliotheque;
mod brume_editeur;
mod calques;
mod camera;
mod conduite;
mod controle;
mod enseignes;
mod ensembles;
mod fonds_marins;

pub use conduite::declarer_source as declarer_source_vehicule;
pub use pilotage::declarer_source as declarer_source_aeronef;
mod copier;
mod decor;
mod depart;
mod discord;
#[cfg(feature = "remote")]
mod distant;
mod fichiers;
mod fondations;
mod gizmo;
mod heure;
mod lampes;
mod lueur;
mod marqueurs;
mod mesure;
#[cfg(feature = "mesures")]
pub(crate) mod mesure_terrain;
mod meteo;
mod minicarte;
mod modeles;
mod nature;
mod nature_flux;
pub mod navires;
mod notifications;
mod outils;
mod paysage;
mod pilotage;
mod pose_ligne;
mod promenade;
pub(crate) mod publication;
mod raccourcis;
mod references;
mod releve;
mod sante;
mod scene;
mod semblables;
mod sol_biome;
mod sol_peint;
mod sons;
mod terrain_fin;
mod textures;
#[cfg(feature = "trajet")]
mod trajet;
mod ui;
mod vues_conduite;

use std::path::PathBuf;

use bevy::{
    light::{Atmosphere, SunDisk, atmosphere::ScatteringMedium, light_consts::lux},
    math::ops,
    prelude::*,
};
use bevy_egui::EguiPrimaryContextPass;
use mcf_ambiance::brume::milieu_terre;
use mcf_ambiance::qualite::PorteeOmbres;
use mcf_carte::{Carte, Densite, Famille, Id, relief::Pinceau};
use mcf_geo::{ClasseRoute, P2};
use notifications::{Niveau, Nouvelle};

/// Couche de rendu vue seulement par la caméra Plan.
pub const COUCHE_PLAN: usize = 1;
/// Couche de rendu vue seulement par la caméra 3D.
pub const COUCHE_3D: usize = 2;

/// Le projet de carte ouvert : l'unique source de vérité.
#[derive(Resource)]
pub struct Projet {
    /// Document (données sources, historique, dérivés).
    pub carte: Carte,
    /// Dernier message pour la barre d'état.
    pub message: String,
    /// Le message est une erreur ou une mise en garde.
    pub erreur: bool,
    /// Notifications à afficher (relevées à chaque image par `notifications::afficher`).
    pub nouvelles: Vec<Nouvelle>,
}

impl Projet {
    /// Message de la barre d'état, doublé d'une notification.
    fn noter(&mut self, niveau: Niveau, titre: Option<String>, m: impl Into<String>) {
        self.message = m.into();
        // Une mise en garde compte comme une erreur pour la barre d'état (et pour « cliquez encore pour
        // abandonner » de l'ouverture).
        self.erreur = matches!(niveau, Niveau::Attention | Niveau::Erreur);
        self.nouvelles.push(Nouvelle {
            niveau,
            titre,
            texte: self.message.clone(),
        });
    }

    fn info(&mut self, m: impl Into<String>) {
        self.noter(Niveau::Info, None, m);
    }

    /// Action réussie qui mérite d'être vue (enregistrement, export, ouverture).
    fn succes(&mut self, titre: impl Into<String>, m: impl Into<String>) {
        self.noter(Niveau::Succes, Some(titre.into()), m);
    }

    /// À surveiller, sans échec.
    fn attention(&mut self, m: impl Into<String>) {
        self.noter(Niveau::Attention, None, m);
    }

    fn echec(&mut self, m: impl Into<String>) {
        self.noter(Niveau::Erreur, None, m);
    }

    /// Note le résultat d'une commande dont la réussite mérite une notification verte.
    fn resultat_succes<T>(&mut self, titre: &str, r: Result<T, String>, ok: impl FnOnce(T) -> String) {
        match r {
            Ok(v) => {
                let m = ok(v);
                self.succes(titre, m);
            }
            Err(e) => self.echec(e),
        }
    }

    /// Note le résultat d'une commande.
    fn resultat<T>(&mut self, r: Result<T, String>, ok: impl FnOnce(T) -> String) {
        match r {
            Ok(v) => {
                let m = ok(v);
                self.info(m);
            }
            Err(e) => self.echec(e),
        }
    }
}

/// Étapes du déroulé de conception (spec §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Etape {
    /// Créer / ouvrir la carte, calques de référence.
    Cadre,
    /// Sculpter le relief.
    Relief,
    /// Rivières, cascades, grottes et souterrains.
    Eau,
    /// Tracer le réseau routier.
    Reseau,
    /// Peindre le sol (revêtements), après le terrain et les routes.
    Sol,
    /// Peindre les biomes (forêts, prairies, désert…), neige d'altitude.
    Nature,
    /// Affecter les îlots.
    Quartiers,
    /// Faire pousser et ajuster le bâti ; objets et marqueurs.
    Bati,
    /// Exporter.
    Export,
}

impl Etape {
    /// Toutes les étapes, dans l'ordre (touches 1 à 9).
    pub const TOUTES: [Self; 9] = [
        Self::Cadre,
        Self::Relief,
        Self::Eau,
        Self::Reseau,
        Self::Sol,
        Self::Nature,
        Self::Quartiers,
        Self::Bati,
        Self::Export,
    ];

    /// Sous-titre (ce qu'on y fait).
    pub const fn resume(self) -> &'static str {
        match self {
            Self::Cadre => "Créer, ouvrir, enregistrer ; calques de référence",
            Self::Relief => "Collines, vallées, plateaux",
            Self::Eau => "Rivières, cascades, grottes et souterrains",
            Self::Reseau => "Tracer et modifier les routes",
            Self::Sol => "Bitume, gravier, dalles… au pinceau ou par zone",
            Self::Nature => "Forêts, prairies, désert au pinceau ; neige des sommets",
            Self::Quartiers => "Donner un usage aux îlots",
            Self::Bati => "Bâtiments, objets et marqueurs",
            Self::Export => "Plan, minimap, graphe GPS",
        }
    }

    /// Icône du rail des étapes (Lucide).
    pub const fn icone(self) -> &'static str {
        match self {
            Self::Cadre => crate::icones::CARTE,
            Self::Relief => crate::icones::RELIEF,
            Self::Eau => crate::icones::EAU,
            Self::Reseau => crate::icones::RESEAU,
            Self::Sol => crate::icones::SOL,
            Self::Nature => crate::icones::ARBRES,
            Self::Quartiers => crate::icones::QUARTIERS,
            Self::Bati => crate::icones::BATI,
            Self::Export => crate::icones::EXPORTER,
        }
    }

    /// Nom affiché.
    pub const fn nom(self) -> &'static str {
        match self {
            Self::Cadre => "Cadre",
            Self::Relief => "Relief",
            Self::Eau => "Eau",
            Self::Reseau => "Réseau",
            Self::Sol => "Sol",
            Self::Nature => "Nature",
            Self::Quartiers => "Quartiers",
            Self::Bati => "Bâti",
            Self::Export => "Exporter",
        }
    }

    /// Numéro de l'étape (1 à 9), aussi sa touche.
    pub fn numero(self) -> usize {
        Self::TOUTES.iter().position(|e| *e == self).unwrap_or(0) + 1
    }

    /// Outil pris en entrant dans l'étape.
    const fn outil_par_defaut(self) -> Outil {
        match self {
            Self::Cadre | Self::Export => Outil::Selection,
            Self::Relief => Outil::Pinceau(Pinceau::Lever),
            Self::Eau => Outil::Riviere,
            Self::Reseau => Outil::Tracer,
            Self::Sol => Outil::PeindreSol(Some(mcf_carte::peinture::Surface::TOUTES[0])),
            Self::Nature => Outil::PeindreNature(Some(0)),
            Self::Quartiers => Outil::Affecter,
            Self::Bati => Outil::Selection,
        }
    }
}

/// Outil actif.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outil {
    /// Sélectionner, déplacer (bâtiments, points de tracé).
    Selection,
    /// Tracer une route (clics, Entrée pour finir).
    Tracer,
    /// Tracer une ligne électrique (clics, Entrée pour finir) : un trait sur la carte, rien de généré.
    LigneElectrique,
    /// Sculpter le relief.
    Pinceau(Pinceau),
    /// Affecter l'îlot cliqué à une famille et une densité.
    Affecter,
    /// Dessiner une zone libre (clics, Entrée pour finir).
    ZoneLibre,
    /// Faire pousser le bâti du quartier cliqué.
    Lotir,
    /// Faire glisser le calque de référence actif.
    DeplacerReference,
    /// Cliquer deux repères du calque actif (distance connue), puis caler son échelle.
    CalerReference,
    /// Relevé assisté : cliquer une couleur du calque en couleurs (eau, tache, route) pour obtenir des propositions.
    Releve,
    /// Peindre sur le calque de relief actif (niveaux de gris) avant de l'appliquer.
    PeindreCalque(mcf_carte::relief_image::PinceauCalque),
    /// Peindre un revêtement sur le sol au pinceau (`None` : gomme).
    PeindreSol(Option<mcf_carte::peinture::Surface>),
    /// Remplir une zone de revêtement : clics du contour, Entrée pour finir (`None` : gomme).
    ZoneSol(Option<mcf_carte::peinture::Surface>),
    /// Peindre un biome au pinceau : rang dans les palettes de l'onglet Nature (`None` : gomme de tous les biomes).
    PeindreNature(Option<u16>),
    /// Poser le bâtiment modélisé d'indice donné du catalogue (clic : poser, R : tourner de 90°).
    Poser(usize),
    /// Poser l'objet de la bibliothèque à cette place (décor : clic pour poser, R : tourner de 90°).
    PoserObjet(mcf_carte::bibliotheque::Place),
    /// Aligner des objets sur un segment, puis valider la rangée entière.
    PoserLigne(mcf_carte::bibliotheque::Place),
    /// Poser un marqueur (clic).
    Marqueur,
    /// Tracer une rivière de la source vers l'embouchure (clics, Entrée pour finir).
    Riviere,
    /// Poser une cascade sur une rivière (clic sur la rivière).
    Cascade,
    /// Tracer une grotte depuis son entrée (clics, Entrée pour finir).
    Grotte,
    /// Mesurer (lot S3) : clics = points d'une polyligne de mesure ; rien n'est écrit dans la carte.
    Mesurer,
}

/// Ce qui est sélectionné.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Selection {
    /// Rien.
    #[default]
    Rien,
    /// Un ou plusieurs bâtiments.
    Batiments(Vec<Id>),
    /// Un tronçon de route.
    Troncon(Id),
    /// Une affectation d'îlot ou une zone libre.
    Quartier(Id),
    /// Une ligne électrique.
    LigneElectrique(Id),
    /// Un ou plusieurs objets de décor.
    Objets(Vec<Id>),
    /// Un marqueur.
    Marqueur(Id),
    /// Une rivière.
    Riviere(Id),
    /// Une grotte.
    Grotte(Id),
    /// Un arbre ou un buisson de la nature (tiré par un biome ou posé à la main), déplacé au gizmo (E6, point 3).
    Plante(Box<mcf_monde::rendu::nature::PlanteVisee>),
}

/// Ce qu'on fait glisser.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CibleGlisse {
    /// Les bâtiments sélectionnés.
    Batiments,
    /// Les objets de décor sélectionnés.
    Objets,
    /// Un calque de référence.
    Reference(Id),
    /// Un marqueur.
    Marqueur(Id),
    /// Un point cliqué d'une rivière ou d'une grotte (`grotte` : sinon rivière).
    PointPaysage {
        /// Rivière ou grotte.
        id: Id,
        /// Grotte (sinon rivière).
        grotte: bool,
        /// Indice du point.
        index: usize,
    },
    /// Un sommet d'une zone libre.
    SommetZone {
        /// Zone.
        zone: Id,
        /// Indice du sommet.
        index: usize,
    },
    /// Une poignée du gizmo des bâtiments sélectionnés (poignée, pivot, repères d'écran pris à la saisie).
    Gizmo(gizmo::Saisie),
    /// Rectangle de sélection tiré à la souris depuis un endroit vide (`Glisse::ecran` : ses deux coins). Un
    /// relâchement sans avoir bougé vaut un clic simple. `ajouter` : Ctrl tenu, la sélection courante est gardée.
    Rectangle {
        /// Ajouter à la sélection au lieu de la remplacer.
        ajouter: bool,
    },
    /// Un point de contrôle d'un tronçon (`index` dans la polyligne de contrôle, extrémités comprises).
    Poignee {
        /// Tronçon.
        troncon: Id,
        /// Indice du point.
        index: usize,
        /// Nombre de points de contrôle.
        nombre: usize,
    },
}

/// Distance à l'écran (pixels) dont le curseur doit s'éloigner de son point de départ pour qu'un appui devienne un
/// glisser. En deçà, c'est un clic (tremblement de la main) : rien ne bouge, quelle que soit la distance au sol
/// que ces pixels représentent. Au-delà, le geste compte au millimètre près (plus de zone morte en mètres).
pub const SEUIL_GLISSER_PX: f32 = 4.0;

/// Mouvement fin (Maj tenu pendant un glisser) : le point suit le curseur dix fois moins vite. Sans lui, un pixel
/// vaut environ 5 mm au sol à la distance minimale de la caméra 3D, et 2 cm au zoom maximal du Plan.
pub const FACTEUR_FIN: f64 = 0.1;

/// Un geste de glisser en cours : rien n'est écrit dans la carte avant le relâchement (une seule annulation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glisse {
    /// Point de départ (m).
    pub depart: P2,
    /// Point courant (m).
    pub actuel: P2,
    /// Curseur à l'écran (pixels) au départ et maintenant : gestes qui ne suivent pas le sol (hauteur,
    /// inclinaison). Mis à jour même quand le curseur ne vise plus le terrain (ciel).
    pub ecran: [Vec2; 2],
    /// Cible.
    pub cible: CibleGlisse,
    /// Le curseur s'est éloigné d'au moins [`SEUIL_GLISSER_PX`] de son point de départ à l'écran. Tant que c'est
    /// faux, le geste est un clic : l'aperçu et le relâchement ne changent rien.
    pub bouge: bool,
    /// Aimant géométrique (S2 b) : déplacement au sol accroché (sommet d'une empreinte sur une cible), pris à la
    /// place des crans de grille. None : crans habituels (ou Alt, ou rien à portée).
    pub accroche: Option<P2>,
}

impl Glisse {
    /// Geste qui commence en `depart` (m), curseur en `px` à l'écran.
    pub fn nouveau(depart: P2, px: Vec2, cible: CibleGlisse) -> Self {
        Self {
            depart,
            actuel: depart,
            ecran: [px, px],
            cible,
            bouge: false,
            accroche: None,
        }
    }
}

/// Disposition des vues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    /// Plan seul.
    Plan,
    /// 3D avec la mini-carte (Plan en incrustation).
    Perspective,
    /// Plan à gauche, 3D à droite.
    Partagee,
}

/// État d'édition (outils, sélection, saisies de l'interface).
#[derive(Resource)]
pub struct Edition {
    /// Étape courante.
    pub etape: Etape,
    /// Outil courant.
    pub outil: Outil,
    /// Classe des routes tracées.
    pub classe: ClasseRoute,
    /// Famille affectée.
    pub famille: Famille,
    /// Densité affectée.
    pub densite: Densite,
    /// Rayon du pinceau (m).
    pub rayon: f64,
    /// Force du pinceau (m/s pour lever / abaisser / naturel, fraction par seconde sinon).
    pub force: f64,
    /// Altitude cible de « Aplanir » (m).
    pub cible: f64,
    /// Points cliqués du tracé ou de la zone en cours.
    pub points: Vec<P2>,
    /// Sélection.
    pub selection: Selection,
    /// Glisser en cours.
    pub glisse: Option<Glisse>,
    /// Point du tronçon sélectionné sous le curseur (indice dans son tracé) : surligné, pris au clic.
    pub poignee_survolee: Option<usize>,
    /// Disposition des vues.
    pub disposition: Disposition,
    /// Promenade en cours (personnage au sol, voir `promenade`).
    pub promenade: bool,
    /// Navigation en cours (navire piloté, voir `navires`).
    pub navigation: bool,
    /// Conduite en cours (véhicule piloté, voir `conduite`), ou pilotage si `vol`.
    pub conduite: bool,
    /// La conduite en cours est un vol en hélicoptère (voir `pilotage`).
    pub vol: bool,
    /// Point de la carte sous la souris (m) et son altitude.
    pub curseur: Option<(P2, f64)>,
    /// Vue où se trouve ce point.
    pub vue_curseur: Option<camera::Vue>,
    /// Départ choisi au menu « Jouer d'ici » (clic droit), pris par le mode lancé (voir `depart`).
    pub depart: Option<depart::Depart>,
    /// Accroche des tracés aux routes existantes (désactivable avec Alt).
    pub accroche: bool,
    /// Aimant géométrique (S2) : point visé sous le curseur et tolérance (m), pour le repère et le prochain point.
    pub aimant_vise: Option<(accroche::Accroche, f64)>,
    /// Outil Mesurer : mesure figée (double-clic ou Entrée) ; le prochain clic en commence une autre.
    pub mesure_figee: bool,
    /// Longueur tapée au clavier pendant un tracé (S3 c) ; Entrée pose le point suivant à cette distance.
    pub saisie_longueur: String,
    /// Chemin saisi (ouvrir / enregistrer).
    pub chemin: String,
    /// Nom saisi d'une nouvelle carte.
    pub nouveau_nom: String,
    /// Nouveau nom saisi pour la carte ouverte (« Renommer la carte », E6 point 5) ; vide = nom actuel affiché.
    pub nom_carte: String,
    /// Côté saisi d'une nouvelle carte (m).
    pub nouvelle_taille: f64,
    /// Autoriser le remplacement d'un export existant.
    pub ecraser_export: bool,
    /// « Publier sur le jeu » (étape Exporter) : dépôt du jeu, état du fil de fond.
    pub publication: publication::Publication,
    /// Bâtiments en conflit avec une emprise (recalculé avec la scène).
    pub conflits: Vec<Id>,
    /// Durée du dernier recalcul de la scène (ms), pour les budgets du §12.
    pub duree_scene_ms: f64,
    /// Altitude figée du plan visé pendant un coup de pinceau en 3D (sinon le pinceau « grimpe » sur la colline
    /// qu'il est en train de lever).
    pub plan_pinceau: Option<f64>,
    /// Nom de voie en cours de saisie (tronçon, texte).
    pub nom_saisi: Option<(Id, String)>,
    /// Enseigne en cours de saisie ; appliquée d'un seul geste.
    pub enseigne_saisie: Option<(Id, mcf_carte::batiments::Enseigne)>,
    /// Calque de référence actif (réglages, outils Déplacer / Caler).
    pub reference_active: Option<Id>,
    /// Réglages du calque actif en cours de saisie : affichés en direct, écrits dans la carte (une étape
    /// d'historique) par « Appliquer ».
    pub reference_saisie: Option<(Id, mcf_carte::Reference)>,
    /// Chemin saisi de l'image à importer.
    pub chemin_image: String,
    /// Distance réelle entre les deux repères du calage (m).
    pub distance_calage: f64,
    /// Relevé assisté sur le calque actif (propositions en attente).
    pub releve: releve::EtatReleve,
    /// Relief depuis un calque : altitude du noir (m).
    pub relief_noir_m: f64,
    /// Relief depuis un calque : altitude du blanc (m).
    pub relief_blanc_m: f64,
    /// Relief depuis un calque : lissage (m).
    pub relief_lissage_m: f64,
    /// Relief depuis un calque : niveaux (équilibre clair / foncé).
    pub relief_niveaux: mcf_carte::relief_image::Niveaux,
    /// Pinceau de calque : rayon (m), force (part du chemin par seconde au centre) et gris visé par « Niveau ».
    pub calque_rayon_m: f64,
    /// Force du pinceau de calque (0 à 1 par seconde).
    pub calque_force: f64,
    /// Gris visé par « Niveau » (0 à 1).
    pub calque_gris: f64,
    /// Plage d'altitude d'une nouvelle carte (m) : minimum et maximum.
    pub nouvelle_plage_m: (f64, f64),
    /// Cap du prochain bâtiment modélisé posé (degrés).
    pub cap_pose: f64,
    /// Gizmo de transformation affiché (touche G).
    pub gizmo_visible: bool,
    /// Accroche des déplacements, hauteurs et rotations (bouton 🧲 du bandeau ; Alt : libre).
    pub aimant: gizmo::Aimant,
    /// Rayon de « Sélectionner les mêmes dans un rayon » (menu du clic droit), en mètres.
    pub rayon_semblables: f64,
    /// Icône du prochain marqueur (pack de marqueurs).
    pub icone_marqueur: String,
    /// Couleur du prochain marqueur (sRGB).
    pub couleur_marqueur: [u8; 3],
    /// Sélecteur d'icônes (recherche, famille).
    pub selecteur_marqueur: marqueurs::Selecteur,
    /// Nom du prochain marqueur.
    pub nom_marqueur: String,
    /// Largeur de la prochaine rivière (m).
    pub largeur_riviere: f64,
    /// Profondeur de la prochaine rivière (m).
    pub profondeur_riviere: f64,
    /// Hauteur de la prochaine cascade posée (m).
    pub hauteur_cascade: f64,
    /// Largeur de la prochaine grotte (m).
    pub largeur_grotte: f64,
    /// Hauteur de la prochaine grotte (m).
    pub hauteur_grotte: f64,
    /// Note de marqueur en cours de saisie.
    pub note_saisie: Option<(Id, String)>,
    /// Genre du prochain ouvrage souterrain.
    pub genre_souterrain: mcf_carte::paysage::GenreSouterrain,
    /// Ouvrage enterré sur toute sa longueur (sinon entrée à l'air libre au premier point).
    pub souterrain_enterre: bool,
    /// Profondeur de la voûte sous le terrain d'un ouvrage enterré (m).
    pub profondeur_souterrain: f64,
    /// Presse-papiers (Ctrl+C / Ctrl+X, Ctrl+V).
    pub presse_papiers: copier::PressePapiers,
    /// Fenêtre d'aide des raccourcis ouverte (touche H, module `raccourcis`).
    pub aide_raccourcis: bool,
    /// Peinture du sol : rayon du pinceau (m).
    pub sol_rayon: f64,
    /// Peinture du sol : part du rayon peinte à pleine force (0 à 1).
    pub sol_durete: f64,
    /// Peinture du sol : débit (part du chemin parcourue en 1/8 s au centre, 0 à 1).
    pub sol_debit: f64,
    /// Peinture du sol : fondu du bord d'une zone remplie (m).
    pub sol_fondu: f64,
    /// Onglet Nature : rayon du pinceau (m).
    pub nature_rayon: f64,
    /// Onglet Nature : débit (part du chemin vers la densité pleine parcourue en 1/8 s au centre, 0 à 1).
    pub nature_debit: f64,
    /// Onglet Nature : coup de pinceau noté par `outils::souris`, appliqué par `nature::appliquer_coup`.
    pub coup_nature: Option<P2>,
    /// Onglet Nature : plantes affichées par le streaming (toutes couches).
    pub nature_apercu: usize,
    /// Plantes déplacées depuis la dernière image : (ancienne position, nouvelle position), lues par le flux de la
    /// nature (effacement tout de suite, chunks à refaire).
    pub nature_deplacements: Vec<(P2, P2)>,
    /// Onglet Nature : modèles des plantes affichées introuvables, `(identifiant, chemin attendu ou raison)`,
    /// triés. Le panneau les montre : jamais 0 plante sans explication.
    pub nature_manquants: Vec<(String, String)>,
    /// Onglet Nature : plantes non affichées faute de modèle (dernière image où il en manquait).
    pub nature_sans_modele: usize,
    /// Onglet Nature : bilan du streaming (instances et chunks par couche).
    pub nature_flux: nature_flux::BilanNature,
}

impl Default for Edition {
    fn default() -> Self {
        Self {
            etape: Etape::Reseau,
            outil: Outil::Tracer,
            classe: ClasseRoute::Rue,
            famille: Famille::Residentiel,
            densite: Densite::Moyenne,
            rayon: 20.0,
            force: 3.0,
            cible: 0.0,
            points: Vec::new(),
            selection: Selection::Rien,
            glisse: None,
            poignee_survolee: None,
            disposition: Disposition::Perspective,
            promenade: false,
            navigation: false,
            conduite: false,
            vol: false,
            curseur: None,
            vue_curseur: None,
            depart: None,
            accroche: true,
            aimant_vise: None,
            mesure_figee: false,
            saisie_longueur: String::new(),
            chemin: String::new(),
            nouveau_nom: "ma_carte".into(),
            nom_carte: String::new(),
            nouvelle_taille: 1536.0,
            ecraser_export: false,
            publication: publication::Publication::default(),
            conflits: Vec::new(),
            duree_scene_ms: 0.0,
            plan_pinceau: None,
            nom_saisi: None,
            enseigne_saisie: None,
            reference_active: None,
            reference_saisie: None,
            chemin_image: String::new(),
            distance_calage: 1000.0,
            releve: releve::EtatReleve::default(),
            relief_noir_m: 0.0,
            relief_blanc_m: 400.0,
            relief_lissage_m: 20.0,
            relief_niveaux: mcf_carte::relief_image::Niveaux::default(),
            calque_rayon_m: 500.0,
            calque_force: 0.6,
            calque_gris: 0.5,
            nouvelle_plage_m: (-64.0, 448.0),
            cap_pose: 0.0,
            gizmo_visible: true,
            aimant: gizmo::Aimant::default(),
            rayon_semblables: 30.0,
            icone_marqueur: mcf_carte::paysage::ICONE_DEFAUT.into(),
            couleur_marqueur: mcf_carte::paysage::COULEUR_DEFAUT,
            selecteur_marqueur: marqueurs::Selecteur::default(),
            nom_marqueur: "Repère".into(),
            sol_rayon: 4.0,
            sol_durete: 0.6,
            sol_debit: 0.5,
            sol_fondu: 0.5,
            nature_rayon: 30.0,
            nature_debit: 0.5,
            coup_nature: None,
            nature_apercu: 0,
            nature_deplacements: Vec::new(),
            nature_manquants: Vec::new(),
            nature_sans_modele: 0,
            nature_flux: nature_flux::BilanNature::default(),
            largeur_riviere: 8.0,
            profondeur_riviere: 1.5,
            hauteur_cascade: 6.0,
            largeur_grotte: 6.0,
            hauteur_grotte: 4.5,
            note_saisie: None,
            genre_souterrain: mcf_carte::paysage::GenreSouterrain::Grotte,
            souterrain_enterre: false,
            profondeur_souterrain: 6.0,
            presse_papiers: copier::PressePapiers::Vide,
            aide_raccourcis: false,
        }
    }
}

impl Edition {
    /// ² (touche au-dessus de Tab) : passe à l'outil de sélection de l'étape (dans le Relief, il choisit les
    /// rivières, grottes et marqueurs). Abandonne le tracé en cours.
    pub fn outil_selection(&mut self) -> bool {
        self.outil = Outil::Selection;
        self.points.clear();
        true
    }

    /// Change d'étape (abandonne le tracé en cours).
    pub fn aller_a(&mut self, etape: Etape) {
        self.etape = etape;
        self.outil = etape.outil_par_defaut();
        self.points.clear();
        self.glisse = None;
    }
}

/// Zone de l'écran laissée aux vues par les panneaux, et état de la souris / du clavier côté egui (image
/// précédente).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct ZoneVues {
    /// Rectangle logique (pixels de fenêtre) des vues.
    pub rect: Rect,
    /// La souris est au-dessus d'un panneau egui.
    pub souris_sur_ui: bool,
    /// Un champ egui a le clavier.
    pub clavier_ui: bool,
}

/// Options du pilotage par l'IA (`--remote`, `--remote-lecture-seule`).
#[derive(Debug, Clone, Copy, Default)]
pub struct OptionsDistant {
    /// `--remote-lecture-seule` : refuser les méthodes qui écrivent dans la carte (lots suivants ; ce lot n'en a
    /// aucune).
    pub lecture_seule: bool,
}

/// Installe le module Conception (onglet « Carte » du moteur). `dossier` : projet de carte à ouvrir (sinon la carte
/// de test). `distant` : pilotage par l'IA demandé (n'a d'effet qu'avec la feature `remote`).
pub fn installer(app: &mut App, dossier: Option<PathBuf>, distant: Option<OptionsDistant>) {
    let (carte, message, erreur) = match dossier.as_deref().map(Carte::ouvrir) {
        Some(Ok(c)) => {
            let m = format!("Carte « {} » ouverte.", c.manifeste.nom);
            (c, m, false)
        }
        Some(Err(e)) => (
            carte_de_test(),
            format!("Ouverture refusée : {e}. Carte de test affichée."),
            true,
        ),
        None => (
            carte_de_test(),
            "Carte de test chargée. Choisissez une étape à gauche ; Tab bascule Plan / 3D.".into(),
            false,
        ),
    };
    let mut edition = Edition::default();
    if let Some(d) = &dossier {
        edition.chemin = d.display().to_string();
    }
    app.insert_resource(Projet {
        nouvelles: vec![Nouvelle {
            niveau: if erreur { Niveau::Erreur } else { Niveau::Succes },
            titre: Some(
                if erreur {
                    "Ouverture refusée"
                } else {
                    "Carte prête"
                }
                .into(),
            ),
            texte: message.clone(),
        }],
        carte,
        message,
        erreur,
    })
    .insert_resource(edition)
    .insert_resource(affichage::Affichage::charger())
    .init_resource::<enseignes::Variantes>()
    .init_resource::<ZoneVues>()
    .init_resource::<controle::PanneauControle>()
    .init_resource::<accroche::IndexAccroche>()
    .init_resource::<fichiers::Dialogue>()
    .init_resource::<notifications::Notifications>()
    .add_plugins((
        camera::CamerasPlugin,
        scene::ScenePlugin,
        outils::OutilsPlugin,
        textures::TexturesPlugin,
        references::ReferencesPlugin,
        promenade::PromenadePlugin,
        navires::NaviresPlugin,
        gizmo::GizmoPlugin,
        modeles::ModelesPlugin,
        decor::DecorPlugin,
        bibliotheque::BibliothequePlugin,
        terrain_fin::TerrainFinPlugin,
        meteo::MeteoPlugin,
        paysage::PaysagePlugin,
        marqueurs::MarqueursPlugin,
    ))
    .add_plugins((nature::NaturePlugin, nature_flux::NatureFluxPlugin))
    .add_plugins(sons::SonsPlugin)
    // Lueur de la ville au-dessus des quartiers (E10, étape 2).
    .add_plugins(lueur::LueurPlugin)
    // Discord Rich Presence (E6 point 6), éteint sans identifiant d'application.
    .add_plugins(discord::DiscordPlugin)
    // Mipmaps des textures des modèles posés (bâtiments, décor) : sans elles, moiré au loin (E-41 c, même plugin que
    // le jeu).
    .insert_resource(mcf_monde::rendu::DossiersModeles(vec![
        modeles::DOSSIER.into(),
        bibliotheque::DOSSIER.into(),
    ]))
    .add_plugins(mcf_monde::rendu::McfMipmapsModelesPlugin)
    .add_plugins((
        sol_peint::SolPeintPlugin,
        fonds_marins::FondsMarinsPlugin,
        conduite::ConduitePlugin,
        pilotage::PilotagePlugin,
        depart::DepartPlugin,
        semblables::SemblablesPlugin,
        calques::CalquesPlugin,
        pose_ligne::PoseLignePlugin,
        heure::HeurePlugin,
        minicarte::MiniCartePlugin,
        // Journal de santé (temps d'image, entités, assets, mémoire, historique) : une ligne par minute.
        sante::SantePlugin,
    ))
    .add_systems(
        OnEnter(crate::moteur::Module::Carte),
        (notifications::bienvenue, preparer).in_set(crate::moteur::Preparation::Principale),
    )
    // Voile de jour (rayons du soleil dans la brume, C-2026-12-15-N4 point 3) : après le réglage de la qualité
    // (`heure::HeurePlugin`).
    .add_systems(
        Update,
        brume_editeur::voile
            .after(brume_editeur::nappe)
            .in_set(crate::moteur::CARTE),
    )
    .add_systems(
        EguiPrimaryContextPass,
        (
            paysage::noms,
            ui::interface,
            enseignes::personnaliser,
            meteo::fenetre,
            navires::tableau,
            conduite::tableau,
            pilotage::tableau,
            depart::menu,
            outils::dessiner_rectangle,
            mesure::afficher,
            notifications::afficher,
        )
            .chain()
            .in_set(crate::moteur::CARTE),
    );
    match distant {
        #[cfg(feature = "remote")]
        Some(o) => distant::installer(app, o),
        #[cfg(not(feature = "remote"))]
        Some(o) => eprintln!(
            "{} ignoré : éditeur compilé sans la feature « remote ».",
            if o.lecture_seule {
                "--remote-lecture-seule"
            } else {
                "--remote"
            }
        ),
        None => {}
    }
    #[cfg(feature = "trajet")]
    trajet::installer(app);
}

/// Carte de test de référence (`mcf_carte::carte_de_test`). Elle est construite par du code testé : un échec ici
/// serait un bogue, on repart alors d'une carte vide plutôt que de planter.
fn carte_de_test() -> Carte {
    mcf_carte::carte_de_test::construire()
        .or_else(|_| Carte::nouvelle(mcf_carte::Manifeste::nouveau("carte_vide", 512.0)))
        .expect("une carte vide de 512 m est toujours valide")
}

/// Aérosols du ciel de l'éditeur (× air pur) : 10 = beau temps ordinaire, visibilité ≈ 90 km.
const AEROSOLS_EDITEUR: f32 = 10.0;

fn preparer(mut commands: Commands, mut milieux: ResMut<Assets<ScatteringMedium>>) {
    // Lumière ambiante : donnée par le ciel (`AtmosphereEnvironmentMapLight` sur la caméra 3D), pas par une
    // constante qui aplatit tout.
    commands.insert_resource(GlobalAmbientLight::NONE);
    let ombres = portee_ombres();
    commands.insert_resource(ombres);
    // Air de la Terre corrigé (`mcf_ambiance::brume::milieu_terre` : Mie de `ScatteringMedium::earth` inversée),
    // beau temps ordinaire : même ciel que la démo d'ambiance et la vitrine.
    commands.spawn(Atmosphere::earth(milieux.add(milieu_terre(AEROSOLS_EDITEUR))));
    commands.spawn((
        Name::new("Soleil"),
        // Soleil fixe, sauf quand le cycle jour / nuit est actif (`heure`).
        heure::SoleilEditeur,
        // La voûte et le relief sont sur la couche 3D. Ils doivent aussi projeter leur ombre.
        bevy::camera::visibility::RenderLayers::from_layers(&[0, COUCHE_3D]),
        DirectionalLight {
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        SunDisk::EARTH,
        // Ombres jusqu'à 1 200 m, 3 cascades (`PorteeOmbres::EDITEUR`, C-2026-12-15-E3) : au-delà, 4 cascades sur
        // toute la carte coûtaient ≈ 36 ms par image sur le fil de rendu (10 800 entités). Réglage à chaud par la
        // ressource.
        ombres.config(),
        Transform::from_rotation(soleil(HAUTEUR_SOLEIL_DEG, AZIMUT_SOLEIL_DEG)),
    ));
}

/// Hauteur du soleil au-dessus de l'horizon (°) : milieu d'après-midi, ombres lisibles sans tomber au crépuscule.
const HAUTEUR_SOLEIL_DEG: f32 = 38.0;
/// Azimut du soleil (°, depuis le nord, sens horaire vu du dessus) : sud-ouest.
const AZIMUT_SOLEIL_DEG: f32 = 220.0;

/// Orientation d'une lumière directionnelle (elle éclaire vers son −Z local) pour un soleil à `hauteur` au-dessus de
/// l'horizon et à l'`azimut` donné. Repère : Y en haut, nord = −Z, est = +X.
fn soleil(hauteur_deg: f32, azimut_deg: f32) -> Quat {
    let (h, az) = (hauteur_deg.to_radians(), azimut_deg.to_radians());
    // Direction vers le soleil.
    let vers_soleil = Vec3::new(
        ops::sin(az) * ops::cos(h),
        ops::sin(h),
        -ops::cos(az) * ops::cos(h),
    );
    Transform::IDENTITY.looking_to(-vers_soleil, Vec3::Y).rotation
}

/// Cascades d'ombre de l'éditeur : [`PorteeOmbres::EDITEUR`] ; `MCF_CASCADES=1` à `4` change leur nombre, pour la
/// mesure (C-2026-12-15-E3 : 3 par défaut, `MCF_CASCADES=4` pour l'ancien réglage). Autre valeur : ignorée, avec un
/// avertissement.
fn portee_ombres() -> PorteeOmbres {
    let mut p = PorteeOmbres::EDITEUR;
    if let Some(v) = std::env::var_os("MCF_CASCADES") {
        match v.to_str().and_then(|t| t.parse::<usize>().ok()) {
            Some(n @ 1..=4) => {
                info!("MCF_CASCADES={n} : {n} cascades d'ombre");
                p.cascades = n;
            }
            _ => warn!("MCF_CASCADES ignorée : nombre de 1 à 4 attendu"),
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soleil_au_sud_ouest_eclaire_vers_le_nord_est_et_le_bas() {
        let eclaire = soleil(38.0, 220.0) * Vec3::NEG_Z;
        assert!(eclaire.y < 0.0, "le soleil éclaire vers le bas : {eclaire}");
        // Sud-ouest → la lumière part vers le nord-est (−Z, +X).
        assert!(eclaire.z < 0.0 && eclaire.x > 0.0, "{eclaire}");
        let hauteur = ops::asin(-eclaire.y).to_degrees();
        assert!((hauteur - 38.0).abs() < 1e-3, "{hauteur}");
    }
}

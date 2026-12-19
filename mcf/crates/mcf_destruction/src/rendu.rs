//! Rendu du décor cassable chez le client (`destruction.md` § 4.6, étape 9b). Feature `rendu`.
//!
//! Le module affiche l'état que le client connaît ([`Recepteur`]) sur les modèles posés par
//! `mcf_monde::rendu::McfBatiPlugin`. Il ne décide rien : aucune collision, aucun état, aucun message vers le
//! serveur ne part d'ici. Il ne lit aucun fichier.
//!
//! L'hôte (le jeu, la démo) remplit deux ressources :
//! - [`EtatClient`] : le [`Recepteur`] du client. L'hôte lui donne les trames du serveur (`etat.0.recevoir`). Le
//!   module appelle seul [`Recepteur::prendre_modifies`] et [`Recepteur::prendre_effets`] : l'hôte ne les appelle
//!   pas, il lit les chocs par le message [`ChocRecu`] ;
//! - [`ModelesCassables`] : la [`Definition`] validée de chaque modèle, l'objet de la carte qui la porte, et les
//!   panneaux cassables des bâtiments.
//!
//! Règles :
//! - **Une seule entité par pièce.** La pièce cassée est l'entité du nœud `MORCEAU_<n>` de l'objet posé
//!   ([`ModeleDecor`], [`NoeudModele`]). La pose reçue (repère du monde) est ramenée au repère du parent du nœud.
//!   La pièce intacte et la pièce cassée ne sont donc jamais affichées ensemble.
//! - **Pas de retour à l'intact.** Les systèmes tournent dans `PostUpdate`, avant la propagation des poses et de la
//!   visibilité. L'état connu est appliqué dans l'image où les [`NoeudModele`] d'un modèle apparaissent (modèle
//!   chargé, chunk rentré, instance recréée par Bevy) : cette image est la première où le modèle est affiché.
//! - **Pièces** : `Libre` et `Endormi` → la pièce suit la pose reçue, lissée ; `Retire` → pièce masquée. Ligne du
//!   résumé (objet loin, sans détail) ou objet retiré : toutes les pièces masquées, le socle reste. Objet remis :
//!   poses d'origine du modèle, pièces visibles.
//! - **Objet qui part entier** (aucun `MORCEAU_<n>`, pièce [`PIECE_ENTIERE`]) : les enfants de la racine posée
//!   suivent la pose. Le nœud `SOCLE`, s'il existe, reçoit le déplacement inverse : il reste à sa place.
//! - **Lissage** : la pièce est affichée avec un retard ([`ReglagesRenduDestruction::retard_lissage_s`], 100 ms
//!   par défaut). Elle va d'une pose reçue à la suivante en ligne droite. Elle n'est jamais extrapolée : sans pose
//!   neuve, elle reste à la dernière pose. Après un trou plus long que le retard, elle rejoint la pose neuve en
//!   « retard » secondes, sans saut. L'horloge est celle de l'arrivée des poses chez le client (`Time`).
//! - **Lumière** : un modèle dont la fiche a `lumiere` reçoit une lumière enfant de chaque nœud `SOCK_LUMIERE`
//!   ([`LampeDeFiche`], `LumiereLocale`, `AllumageDeNuit::Lampadaire` de `mcf_ambiance`). Elle suit la pièce qui
//!   porte le socket. Objet cassé : la lumière est retirée. Objet remis : elle est reposée. Les réglages sont ceux
//!   de `mcf_editor/src/conception/lampes.rs` (couleurs, rayons, angle intérieur, fondu de 80 à 120 m).
//! - **Vitrine** : panneau ouvert = nœud du panneau masqué ([`ModeleBatiment`], [`id_panneau`]).
//! - **Éclats** : à chaque [`EffetChoc`], des éclats partent du point du choc. Même graine chez tous les clients
//!   ([`graine_effet`]). Trois niveaux ([`QualiteEclats`] : 8, 16 ou 24 par effet), [`ECLATS_EN_VIE_MAX`] en vie
//!   au plus, [`VIE_ECLAT_S`] de vie, gravité simple, sans collision, sans ombre, un maillage et un matériau
//!   partagés. Sans `Assets<Mesh>` ni `Assets<StandardMaterial>` (application sans rendu) : aucun éclat.
//! - **Erreur de contenu** : nœud d'une pièce ou d'un socket absent du modèle affiché (modèles différents au
//!   serveur et au client) → un avertissement par modèle, l'objet garde ses autres pièces, jamais de panique.
//! - **Tout est borné** : nœuds lus par modèle, pièces déplacées par image ([`PIECES_PAR_IMAGE_MAX`]), poses
//!   gardées par pièce, éclats, avertissements.
//!
//! Limites : un nœud sans composant `Visibility` ne peut pas être masqué (le chargeur glTF de Bevy en pose un sur
//! chaque nœud) ; l'échelle d'un objet posé est lue comme uniforme (celle de `Placement`) ; les panneaux d'un
//! bâtiment sont à déclarer avant l'affichage de son modèle.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bevy::{
    camera::visibility::VisibilitySystems,
    light::NotShadowCaster,
    math::{Affine3A, DQuat, DVec3},
    prelude::*,
    transform::TransformSystems,
};
use mcf_ambiance::lumieres::{AllumageDeNuit, LumiereLocale};
use mcf_carte::Id;
use mcf_monde::rendu::{ModeleBatiment, ModeleDecor, NoeudModele};

use crate::{
    definition::Definition,
    etat::{EtatMorceau, PIECE_ENTIERE, PoseMorceau},
    fiche::LumiereFiche,
    obstacles::OBJETS_MAX,
    reseau::{EffetChoc, Recepteur, graine_effet},
    vitrine::{PANNEAUX_MAX, Vitrines, id_panneau},
};

/// Retard d'affichage des pièces par défaut (s) : 3 ticks à 30 Hz.
pub const RETARD_LISSAGE_S: f32 = 0.1;
/// Retard d'affichage maximal (s). Une valeur plus grande, négative ou non finie est ramenée dans `[0, max]`.
pub const RETARD_LISSAGE_MAX_S: f32 = 0.5;
/// Éclats en vie au plus, pour tous les effets.
pub const ECLATS_EN_VIE_MAX: usize = 192;
/// Durée de vie d'un éclat (s).
pub const VIE_ECLAT_S: f32 = 1.5;
/// Pièces déplacées par image au plus. Au-delà, les objets suivants attendent l'image d'après.
pub const PIECES_PAR_IMAGE_MAX: usize = 4_096;

/// Poses gardées par pièce : 0,5 s de retard à 60 poses par seconde.
const POSES_GARDEES: usize = 32;
/// Profondeur maximale lue entre un nœud et la racine de son modèle.
const PROFONDEUR_MAX: usize = 64;
/// Entités lues au plus sous la racine d'un modèle.
const ENTITES_PAR_MODELE_MAX: usize = 16_384;
/// Fondu de distance des lampes (m), comme les lampes de l'éditeur.
const FONDU_M: [f32; 2] = [80.0, 120.0];
/// Gravité des éclats (m/s²).
const GRAVITE_M_S2: f32 = 9.81;
/// Impulsion de référence d'un choc (N·s) : les éclats partent à leur vitesse de base.
const IMPULSION_REFERENCE_NS: f32 = 4_000.0;

/// Nombre d'éclats par effet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QualiteEclats {
    /// 8 éclats par effet.
    Bas,
    /// 16 éclats par effet.
    Moyen,
    /// 24 éclats par effet.
    #[default]
    Haut,
}

impl QualiteEclats {
    /// Éclats créés pour un effet.
    pub const fn par_effet(self) -> usize {
        match self {
            Self::Bas => 8,
            Self::Moyen => 16,
            Self::Haut => 24,
        }
    }
}

/// Réglages du rendu de la destruction. Changer une valeur s'applique à l'image suivante.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct ReglagesRenduDestruction {
    /// Retard d'affichage des pièces (s), dans `[0, RETARD_LISSAGE_MAX_S]`. 0 : la dernière pose reçue, sans lissage.
    pub retard_lissage_s: f32,
    /// Nombre d'éclats par effet.
    pub eclats: QualiteEclats,
}

impl Default for ReglagesRenduDestruction {
    fn default() -> Self {
        Self {
            retard_lissage_s: RETARD_LISSAGE_S,
            eclats: QualiteEclats::default(),
        }
    }
}

/// État de la destruction connu du client. L'hôte donne les trames du serveur à `self.0`
/// ([`Recepteur::recevoir`]). Le module de rendu lit cet état et rien d'autre.
#[derive(Resource, Debug, Clone, Default)]
pub struct EtatClient(pub Recepteur);

/// Modèles cassables connus du rendu : définitions validées, objets de la carte, panneaux des bâtiments.
///
/// L'hôte la remplit au chargement du monde, avec les mêmes définitions que le serveur. Un objet sans définition
/// n'est pas touché par le rendu.
#[derive(Resource, Debug, Clone, Default)]
pub struct ModelesCassables {
    modeles: Vec<(String, Definition)>,
    par_nom: BTreeMap<String, usize>,
    objets: BTreeMap<Id, usize>,
    /// Indices des nœuds de panneau (`nodes[k]` du `.glb`), par bâtiment.
    panneaux: BTreeMap<Id, BTreeSet<usize>>,
    nombre_panneaux: usize,
}

impl ModelesCassables {
    /// Donne la définition du modèle `modele`. Un modèle déjà connu reçoit la définition neuve.
    pub fn definir(&mut self, modele: &str, definition: Definition) {
        match self.par_nom.get(modele) {
            Some(&k) => self.modeles[k].1 = definition,
            None => {
                self.par_nom.insert(modele.to_owned(), self.modeles.len());
                self.modeles.push((modele.to_owned(), definition));
            }
        }
    }

    /// Dit que l'objet `id` de la carte ([`ModeleDecor`]) porte le modèle `modele`. Rend `false`, sans rien changer,
    /// si le modèle n'a pas de définition ou si le plafond d'objets est atteint.
    pub fn poser(&mut self, id: Id, modele: &str) -> bool {
        let Some(&k) = self.par_nom.get(modele) else {
            return false;
        };
        if self.objets.len() >= OBJETS_MAX && !self.objets.contains_key(&id) {
            return false;
        }
        self.objets.insert(id, k);
        true
    }

    /// Oublie l'objet `id`. Rend `true` s'il était connu.
    pub fn retirer(&mut self, id: Id) -> bool {
        self.objets.remove(&id).is_some()
    }

    /// Définition du modèle de l'objet `id`.
    pub fn definition(&self, id: Id) -> Option<&Definition> {
        self.objet(id).map(|(_, _, definition)| definition)
    }

    /// Rang, nom et définition du modèle de l'objet `id`.
    fn objet(&self, id: Id) -> Option<(usize, &str, &Definition)> {
        let k = *self.objets.get(&id)?;
        let (nom, definition) = self.modeles.get(k)?;
        Some((k, nom.as_str(), definition))
    }

    /// Dit que le nœud `indice_noeud` du modèle du bâtiment `batiment` ([`ModeleBatiment`]) est un panneau cassable.
    /// Rend `false`, sans rien changer, si le plafond de panneaux est atteint.
    pub fn poser_panneau(&mut self, batiment: Id, indice_noeud: usize) -> bool {
        if self
            .panneaux
            .get(&batiment)
            .is_some_and(|indices| indices.contains(&indice_noeud))
        {
            return true;
        }
        if self.nombre_panneaux >= PANNEAUX_MAX {
            return false;
        }
        self.panneaux.entry(batiment).or_default().insert(indice_noeud);
        self.nombre_panneaux += 1;
        true
    }

    /// Déclare tous les panneaux de `vitrines`. Rend le nombre de panneaux acceptés.
    pub fn poser_vitrines(&mut self, vitrines: &Vitrines) -> usize {
        let mut acceptes = 0;
        for panneau in vitrines.panneaux() {
            if self.poser_panneau(panneau.batiment, panneau.indice_noeud) {
                acceptes += 1;
            }
        }
        acceptes
    }

    /// Oublie les panneaux du bâtiment `batiment`. Rend leur nombre.
    pub fn retirer_batiment(&mut self, batiment: Id) -> usize {
        let retires = self.panneaux.remove(&batiment).map_or(0, |indices| indices.len());
        self.nombre_panneaux -= retires;
        retires
    }

    /// Nombre d'objets de la carte déclarés.
    pub fn nombre_objets(&self) -> usize {
        self.objets.len()
    }

    /// Nombre de panneaux déclarés.
    pub fn nombre_panneaux(&self) -> usize {
        self.nombre_panneaux
    }
}

/// Compteurs du rendu, pour le diagnostic et les mesures.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompteursRendu {
    /// Objets cassables affichés et reliés à leur définition.
    pub objets_lies: usize,
    /// Panneaux affichés et reliés.
    pub panneaux_lies: usize,
    /// Objets dont une pièce bouge encore (pièce libre, ou lissage en cours).
    pub objets_animes: usize,
    /// Pièces déplacées dans la dernière image.
    pub pieces_deplacees: usize,
    /// Pièces reportées à l'image suivante par [`PIECES_PAR_IMAGE_MAX`], depuis le début. Il sature.
    pub pieces_reportees: u64,
    /// Éclats créés depuis le début. Il sature.
    pub eclats_crees: u64,
    /// Éclats non créés par [`ECLATS_EN_VIE_MAX`], depuis le début. Il sature.
    pub eclats_refuses: u64,
    /// Avertissements de contenu écrits (un par modèle, un par bâtiment).
    pub avertissements: u64,
}

/// Choc d'une rupture lu par le rendu, redonné à l'hôte pour le son. Perdable, comme l'[`EffetChoc`].
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct ChocRecu(pub EffetChoc);

/// Lumière posée par le module sur un socket `SOCK_LUMIERE`, d'après la fiche de l'objet `self.0`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LampeDeFiche(pub Id);

/// Éclat d'un choc : entité du client, sans collision, sans ombre.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Eclat {
    /// Vitesse (m/s), repère du monde.
    vitesse: Vec3,
    /// Vitesse de rotation (rad/s) : axe × vitesse.
    rotation: Vec3,
    /// Vie qui reste (s).
    reste_s: f32,
}

/// Systèmes du rendu de la destruction (`PostUpdate`, avant la propagation des poses et de la visibilité).
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RenduDestructionSet;

/// Rendu du décor cassable chez le client. Voir la doc du module.
pub struct McfDestructionRenduPlugin;

impl Plugin for McfDestructionRenduPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EtatClient>()
            .init_resource::<ModelesCassables>()
            .init_resource::<ReglagesRenduDestruction>()
            .init_resource::<CompteursRendu>()
            .init_resource::<Liaisons>()
            .add_message::<ChocRecu>()
            .add_systems(
                PostUpdate,
                (relier, appliquer, animer, eclater, vivre_eclats)
                    .chain()
                    .in_set(RenduDestructionSet)
                    .before(TransformSystems::Propagate)
                    .before(VisibilitySystems::VisibilityPropagate),
            );
    }
}

// ---------------------------------------------------------------------------------------------------------
// Déplacement d'une pièce et lissage
// ---------------------------------------------------------------------------------------------------------

/// Déplacement rigide d'une pièce depuis sa place dans l'objet intact, dans le repère de la racine posée.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Deplacement {
    rotation: Quat,
    translation: Vec3,
}

impl Deplacement {
    /// Pièce à sa place.
    const NUL: Self = Self {
        rotation: Quat::IDENTITY,
        translation: Vec3::ZERO,
    };

    /// Déplacement de la pose `pose` (repère du monde : la pose du repère du modèle, porté par la pièce) pour un
    /// objet posé en `racine`. Calcul en `f64` : la différence de deux positions du monde reste précise.
    fn depuis(pose: &PoseMorceau, racine: &Transform) -> Self {
        let inverse = racine.rotation.as_dquat().inverse();
        let [x, y, z, w] = pose.rotation.map(f64::from);
        let rotation = DQuat::from_xyzw(x, y, z, w);
        let rotation = if rotation.length_squared() > 1e-12 {
            rotation.normalize()
        } else {
            DQuat::IDENTITY
        };
        let echelle = f64::from(racine.scale.x);
        let echelle = if echelle.is_finite() && echelle.abs() > 1e-6 {
            echelle
        } else {
            1.0
        };
        let ecart = DVec3::from_array(pose.position) - racine.translation.as_dvec3();
        Self {
            rotation: (inverse * rotation).normalize().as_quat(),
            translation: (inverse * ecart / echelle).as_vec3(),
        }
    }

    /// Déplacement inverse.
    fn inverse(self) -> Self {
        let rotation = self.rotation.inverse();
        Self {
            rotation,
            translation: -(rotation * self.translation),
        }
    }

    /// Déplacement entre `self` (`t` = 0) et `autre` (`t` = 1).
    fn vers(self, autre: Self, t: f32) -> Self {
        Self {
            rotation: self.rotation.slerp(autre.rotation, t),
            translation: self.translation.lerp(autre.translation, t),
        }
    }

    fn affine(self) -> Affine3A {
        Affine3A::from_rotation_translation(self.rotation, self.translation)
    }
}

/// Pose reçue d'une pièce, datée par l'horloge du client.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Echantillon {
    /// Instant de l'arrivée (s).
    t: f64,
    /// Pose lue dans le [`Recepteur`]. `None` : pièce libre sans pose reçue, à la place de l'objet.
    source: Option<PoseMorceau>,
    deplacement: Deplacement,
}

/// Déplacement affiché à l'instant `t` (déjà retardé). Rend aussi `true` si la dernière pose reçue est atteinte.
///
/// Entre deux poses `a` puis `b`, la pièce part de `a` à l'instant `max(a.t, b.t − retard)` et arrive en `b` à
/// `b.t`. Après un trou plus long que `retard`, elle attend donc en `a` et rejoint `b` en `retard` secondes : la
/// suite des poses affichées est continue. Les poses plus vieilles que `a` sont oubliées.
fn lisser(poses: &mut VecDeque<Echantillon>, t: f64, retard: f64) -> (Deplacement, bool) {
    while poses.len() >= 2 && poses[1].t <= t {
        poses.pop_front();
    }
    match (poses.front(), poses.get(1)) {
        (None, _) => (Deplacement::NUL, true),
        (Some(a), None) => (a.deplacement, true),
        (Some(a), Some(b)) => {
            let debut = a.t.max(b.t - retard);
            let duree = b.t - debut;
            if t <= debut || duree <= 0.0 {
                (a.deplacement, false)
            } else {
                let part = ((t - debut) / duree).clamp(0.0, 1.0) as f32;
                (a.deplacement.vers(b.deplacement, part), false)
            }
        }
    }
}

/// Retard de lissage ramené dans `[0, RETARD_LISSAGE_MAX_S]`. Valeur non finie : le retard par défaut.
fn retard_valide(retard_s: f32) -> f64 {
    if retard_s.is_finite() {
        f64::from(retard_s.clamp(0.0, RETARD_LISSAGE_MAX_S))
    } else {
        f64::from(RETARD_LISSAGE_S)
    }
}

// ---------------------------------------------------------------------------------------------------------
// Liaison entre l'état et les entités affichées
// ---------------------------------------------------------------------------------------------------------

/// Entité d'une pièce d'un objet affiché.
#[derive(Debug, Clone)]
struct PieceLiee {
    /// Numéro de la pièce dans l'état ([`PIECE_ENTIERE`] : l'objet part entier).
    numero: u8,
    entite: Entity,
    /// Pose d'origine du nœud, repère de son parent.
    repos: Transform,
    /// Pose d'origine du parent du nœud, repère de la racine posée, et son inverse.
    parent: Affine3A,
    parent_inverse: Affine3A,
    /// Socle d'un objet qui part entier : il reçoit le déplacement inverse des autres pièces et reste à sa place.
    inverse: bool,
    /// Poses reçues, de la plus vieille à la plus neuve.
    poses: VecDeque<Echantillon>,
}

impl PieceLiee {
    /// Écrit la pose du nœud pour le déplacement `d` de la pièce.
    fn ecrire(&self, d: Deplacement, transforms: &mut Query<&mut Transform>) {
        let Ok(mut pose) = transforms.get_mut(self.entite) else {
            return;
        };
        let neuve = if d == Deplacement::NUL {
            self.repos
        } else {
            let locale = self.parent_inverse * d.affine() * self.parent * self.repos.compute_affine();
            Transform::from_matrix(Mat4::from(locale))
        };
        if *pose != neuve {
            *pose = neuve;
        }
    }
}

/// Objet cassable affiché, relié à sa définition.
#[derive(Debug, Clone)]
struct ObjetLie {
    racine: Entity,
    pieces: Vec<PieceLiee>,
    /// Entités des nœuds `SOCK_LUMIERE`, si la fiche a une lampe.
    sockets: Vec<Entity>,
    /// Lumières posées ([`LampeDeFiche`]). Vide : objet cassé, ou modèle sans lampe.
    lampes: Vec<Entity>,
}

impl ObjetLie {
    /// Applique l'état de l'objet `id` : lampe, visibilité des pièces, pièces au repos. Rend `true` si une pièce
    /// est à animer ([`animer`]).
    #[allow(clippy::too_many_arguments)]
    fn appliquer(
        &mut self,
        id: Id,
        recepteur: &Recepteur,
        lumiere: Option<&LumiereFiche>,
        lampes: &Query<(), With<LampeDeFiche>>,
        transforms: &mut Query<&mut Transform>,
        visibilites: &mut Query<&mut Visibility>,
        commands: &mut Commands,
    ) -> bool {
        let ligne = recepteur.ligne(id);
        // Règle du client au lot 1 : objet cassé = lumière retirée ; objet intact = lumière posée.
        if ligne.is_some() {
            for lampe in self.lampes.drain(..) {
                if lampes.contains(lampe) {
                    commands.entity(lampe).despawn();
                }
            }
        } else if self.lampes.is_empty()
            && let Some(fiche) = lumiere
        {
            for &socket in &self.sockets {
                self.lampes.push(poser_lampe(commands, socket, id, fiche));
            }
        }
        let Some(ligne) = ligne else {
            for piece in &mut self.pieces {
                piece.poses.clear();
                piece.ecrire(Deplacement::NUL, transforms);
                montrer(piece.entite, Visibility::Inherited, visibilites);
            }
            return false;
        };
        // Ligne du résumé (sans détail) ou objet retiré : le socle seul.
        let socle_seul = ligne.revision.is_none() || ligne.retire;
        let mut anime = false;
        let mut masque = false;
        for piece in self.pieces.iter_mut().filter(|piece| !piece.inverse) {
            let etat = if socle_seul {
                Some(EtatMorceau::Retire)
            } else {
                ligne.morceaux.get(&piece.numero).copied()
            };
            match etat {
                Some(EtatMorceau::Retire) => {
                    piece.poses.clear();
                    montrer(piece.entite, Visibility::Hidden, visibilites);
                    masque = true;
                }
                Some(EtatMorceau::Libre | EtatMorceau::Endormi(_)) => {
                    montrer(piece.entite, Visibility::Inherited, visibilites);
                    anime = true;
                }
                // Pièce inconnue de la ligne (modèles différents) : elle reste à sa place.
                None => {
                    piece.poses.clear();
                    piece.ecrire(Deplacement::NUL, transforms);
                    montrer(piece.entite, Visibility::Inherited, visibilites);
                }
            }
        }
        // Socle d'un objet qui part entier : ses parents sont masqués avec l'objet, lui reste affiché.
        for piece in self.pieces.iter().filter(|piece| piece.inverse) {
            let visibilite = if masque {
                Visibility::Visible
            } else {
                Visibility::Inherited
            };
            montrer(piece.entite, visibilite, visibilites);
        }
        anime
    }
}

/// Ce que porte la racine d'un modèle relié.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cle {
    /// Objet du décor ([`ModeleDecor`]).
    Objet(Id),
    /// Bâtiment ([`ModeleBatiment`]).
    Batiment(Id),
}

/// Liens entre l'état du client et les entités affichées.
#[derive(Resource, Debug, Default)]
struct Liaisons {
    objets: BTreeMap<Id, ObjetLie>,
    /// Entité du nœud de chaque panneau relié, par identité du panneau ([`id_panneau`]).
    panneaux: BTreeMap<Id, Entity>,
    /// Racine et panneaux reliés de chaque bâtiment.
    batiments: BTreeMap<Id, (Entity, Vec<Id>)>,
    racines: BTreeMap<Entity, Cle>,
    /// Objets dont une pièce bouge encore.
    actifs: BTreeSet<Id>,
    /// Objets et panneaux reliés dans cette image : leur état est à appliquer.
    a_appliquer: BTreeSet<Id>,
    /// Modèles (rang dans [`ModelesCassables`]) et bâtiments déjà avertis.
    modeles_avertis: BTreeSet<usize>,
    batiments_avertis: BTreeSet<Id>,
}

impl Liaisons {
    /// Oublie le modèle de racine `racine` (entité retirée du monde).
    fn oublier(&mut self, racine: Entity) {
        match self.racines.remove(&racine) {
            Some(Cle::Objet(id)) => {
                if self.objets.get(&id).is_some_and(|objet| objet.racine == racine) {
                    self.objets.remove(&id);
                    self.actifs.remove(&id);
                    self.a_appliquer.remove(&id);
                }
            }
            Some(Cle::Batiment(batiment)) => {
                if self.batiments.get(&batiment).is_some_and(|(e, _)| *e == racine) {
                    self.oublier_batiment(batiment);
                }
            }
            None => {}
        }
    }

    /// Oublie les panneaux reliés du bâtiment `batiment`.
    fn oublier_batiment(&mut self, batiment: Id) {
        if let Some((racine, ids)) = self.batiments.remove(&batiment) {
            self.racines.remove(&racine);
            for id in ids {
                self.panneaux.remove(&id);
                self.a_appliquer.remove(&id);
            }
        }
    }
}

/// Écrit la visibilité du nœud `e`, si elle change.
fn montrer(e: Entity, visibilite: Visibility, visibilites: &mut Query<&mut Visibility>) {
    if let Ok(mut actuelle) = visibilites.get_mut(e)
        && *actuelle != visibilite
    {
        *actuelle = visibilite;
    }
}

/// Entités de nœud sous `racine`, par indice du `.glb` ([`NoeudModele`]). Parcours borné.
fn noeuds_sous(
    racine: Entity,
    enfants: &Query<&Children>,
    noeuds: &Query<&NoeudModele>,
) -> BTreeMap<usize, Entity> {
    let mut carte = BTreeMap::new();
    let mut pile = vec![racine];
    let mut vues = 0;
    while let Some(e) = pile.pop() {
        vues += 1;
        if vues > ENTITES_PAR_MODELE_MAX {
            break;
        }
        if let Ok(noeud) = noeuds.get(e) {
            carte.entry(noeud.0).or_insert(e);
        }
        if let Ok(fils) = enfants.get(e) {
            pile.extend(fils.iter());
        }
    }
    carte
}

/// Lie l'entité `entite` comme pièce `numero` d'un objet de racine `racine`. `None` : l'entité n'a pas de pose, ou
/// la chaîne de ses parents ne mène pas à la racine.
fn lier_piece(
    numero: u8,
    entite: Entity,
    racine: Entity,
    inverse: bool,
    parents: &Query<&ChildOf>,
    transforms: &Query<&mut Transform>,
) -> Option<PieceLiee> {
    let repos = *transforms.get(entite).ok()?;
    let mut parent = Affine3A::IDENTITY;
    let mut n = parents.get(entite).ok()?.parent();
    let mut trouvee = false;
    for _ in 0..PROFONDEUR_MAX {
        if n == racine {
            trouvee = true;
            break;
        }
        parent = transforms.get(n).ok()?.compute_affine() * parent;
        n = parents.get(n).ok()?.parent();
    }
    trouvee.then(|| PieceLiee {
        numero,
        entite,
        repos,
        parent,
        parent_inverse: parent.inverse(),
        inverse,
        poses: VecDeque::new(),
    })
}

/// Relie l'objet `id`, affiché sous `racine`, à sa définition. Sans définition, ou scène pas encore prête : rien.
#[allow(clippy::too_many_arguments)]
fn lier_objet(
    id: Id,
    racine: Entity,
    modeles: &ModelesCassables,
    liaisons: &mut Liaisons,
    compteurs: &mut CompteursRendu,
    noeuds: &Query<&NoeudModele>,
    parents: &Query<&ChildOf>,
    enfants: &Query<&Children>,
    lampes: &Query<(), With<LampeDeFiche>>,
    transforms: &mut Query<&mut Transform>,
) {
    let Some((rang, nom, definition)) = modeles.objet(id) else {
        return;
    };
    let carte = noeuds_sous(racine, enfants, noeuds);
    if carte.is_empty() {
        return;
    }
    // Liaison d'avant (instance de scène recréée, définition changée) : ses pièces reviennent au repos avant la
    // lecture des poses d'origine. Les lumières encore en vie sont gardées.
    let mut lampes_gardees = Vec::new();
    if let Some(ancien) = liaisons.objets.remove(&id) {
        liaisons.racines.remove(&ancien.racine);
        for piece in &ancien.pieces {
            piece.ecrire(Deplacement::NUL, transforms);
        }
        lampes_gardees = ancien
            .lampes
            .into_iter()
            .filter(|lampe| lampes.contains(*lampe))
            .collect();
    }
    let mut manque = false;
    let mut pieces = Vec::new();
    if definition.morceaux.is_empty() {
        // L'objet part entier : tout ce qui est sous la racine posée bouge, sauf le socle.
        if definition.fiche.seuil_rupture_ns().is_some() {
            if let Ok(fils) = enfants.get(racine) {
                for e in fils.iter() {
                    pieces.extend(lier_piece(PIECE_ENTIERE, e, racine, false, parents, transforms));
                }
            }
            if let Some(socle) = &definition.socle {
                match carte
                    .get(&socle.noeud)
                    .and_then(|&e| lier_piece(PIECE_ENTIERE, e, racine, true, parents, transforms))
                {
                    Some(piece) => pieces.push(piece),
                    None => manque = true,
                }
            }
        }
    } else {
        for morceau in &definition.morceaux {
            match carte
                .get(&morceau.noeud)
                .and_then(|&e| lier_piece(morceau.numero, e, racine, false, parents, transforms))
            {
                Some(piece) => pieces.push(piece),
                None => manque = true,
            }
        }
    }
    let mut sockets = Vec::new();
    if definition.fiche.lumiere.is_some() {
        for socket in &definition.lumieres {
            match carte.get(&socket.noeud) {
                Some(&e) => sockets.push(e),
                None => manque = true,
            }
        }
    }
    if manque && liaisons.modeles_avertis.insert(rang) {
        compteurs.avertissements = compteurs.avertissements.saturating_add(1);
        warn!(
            "destruction : le modèle affiché « {nom} » n'a pas tous les nœuds de sa définition (pièce ou socket \
             absent) ; le serveur et le client n'ont pas le même modèle"
        );
    }
    liaisons.objets.insert(
        id,
        ObjetLie {
            racine,
            pieces,
            sockets,
            lampes: lampes_gardees,
        },
    );
    liaisons.racines.insert(racine, Cle::Objet(id));
    liaisons.a_appliquer.insert(id);
}

/// Relie les panneaux déclarés du bâtiment `batiment`, affiché sous `racine`. Sans panneau déclaré, ou scène pas
/// encore prête : rien.
fn lier_batiment(
    batiment: Id,
    racine: Entity,
    modeles: &ModelesCassables,
    liaisons: &mut Liaisons,
    compteurs: &mut CompteursRendu,
    noeuds: &Query<&NoeudModele>,
    enfants: &Query<&Children>,
) {
    let Some(indices) = modeles.panneaux.get(&batiment) else {
        return;
    };
    let carte = noeuds_sous(racine, enfants, noeuds);
    if carte.is_empty() {
        return;
    }
    liaisons.oublier_batiment(batiment);
    let mut ids = Vec::with_capacity(indices.len());
    let mut manque = false;
    for &indice in indices {
        match carte.get(&indice) {
            Some(&e) => {
                let id = id_panneau(batiment, indice);
                liaisons.panneaux.insert(id, e);
                liaisons.a_appliquer.insert(id);
                ids.push(id);
            }
            None => manque = true,
        }
    }
    if manque && liaisons.batiments_avertis.insert(batiment) {
        compteurs.avertissements = compteurs.avertissements.saturating_add(1);
        warn!(
            "destruction : le modèle affiché du bâtiment {} n'a pas tous ses nœuds de panneau ; le serveur et le \
             client n'ont pas le même modèle",
            batiment.0
        );
    }
    liaisons.batiments.insert(batiment, (racine, ids));
    liaisons.racines.insert(racine, Cle::Batiment(batiment));
}

/// Relie les modèles dont les nœuds viennent d'apparaître, et oublie les modèles retirés.
fn relier(
    modeles: Res<ModelesCassables>,
    mut liaisons: ResMut<Liaisons>,
    mut compteurs: ResMut<CompteursRendu>,
    nouveaux: Query<Entity, Added<NoeudModele>>,
    mut decor_retire: RemovedComponents<ModeleDecor>,
    mut bati_retire: RemovedComponents<ModeleBatiment>,
    decor: Query<(Entity, &ModeleDecor)>,
    bati: Query<(Entity, &ModeleBatiment)>,
    noeuds: Query<&NoeudModele>,
    parents: Query<&ChildOf>,
    enfants: Query<&Children>,
    lampes: Query<(), With<LampeDeFiche>>,
    mut transforms: Query<&mut Transform>,
) {
    let liaisons = &mut *liaisons;
    for racine in decor_retire.read().chain(bati_retire.read()) {
        liaisons.oublier(racine);
    }
    // Racines des modèles à relier : celles des nœuds neufs ; et, si les déclarations ont changé, celles qui ne
    // sont pas encore reliées.
    let mut a_lier = BTreeSet::new();
    for noeud in &nouveaux {
        let mut e = noeud;
        for _ in 0..PROFONDEUR_MAX {
            if decor.contains(e) || bati.contains(e) {
                a_lier.insert(e);
                break;
            }
            let Ok(parent) = parents.get(e) else {
                break;
            };
            e = parent.parent();
        }
    }
    if modeles.is_changed() {
        let libres = decor.iter().map(|(e, _)| e).chain(bati.iter().map(|(e, _)| e));
        a_lier.extend(libres.filter(|e| !liaisons.racines.contains_key(e)));
    }
    for racine in a_lier {
        if let Ok((_, &ModeleDecor(id))) = decor.get(racine) {
            lier_objet(
                id,
                racine,
                &modeles,
                liaisons,
                &mut compteurs,
                &noeuds,
                &parents,
                &enfants,
                &lampes,
                &mut transforms,
            );
        } else if let Ok((_, &ModeleBatiment(batiment))) = bati.get(racine) {
            lier_batiment(
                batiment,
                racine,
                &modeles,
                liaisons,
                &mut compteurs,
                &noeuds,
                &enfants,
            );
        }
    }
    compteurs.objets_lies = liaisons.objets.len();
    compteurs.panneaux_lies = liaisons.panneaux.len();
}

/// Applique l'état des objets modifiés chez le client, et des modèles reliés dans cette image.
fn appliquer(
    mut etat: ResMut<EtatClient>,
    modeles: Res<ModelesCassables>,
    mut liaisons: ResMut<Liaisons>,
    lampes: Query<(), With<LampeDeFiche>>,
    mut transforms: Query<&mut Transform>,
    mut visibilites: Query<&mut Visibility>,
    mut commands: Commands,
) {
    let modifies = etat.0.prendre_modifies();
    let Liaisons {
        objets,
        panneaux,
        actifs,
        a_appliquer,
        ..
    } = &mut *liaisons;
    let mut ids = std::mem::take(a_appliquer);
    if modifies.tout {
        ids.extend(objets.keys().copied());
        ids.extend(panneaux.keys().copied());
    } else {
        ids.extend(modifies.objets);
    }
    let recepteur = &etat.0;
    for id in ids {
        if let Some(objet) = objets.get_mut(&id) {
            let lumiere = modeles
                .definition(id)
                .and_then(|definition| definition.fiche.lumiere.as_ref());
            let anime = objet.appliquer(
                id,
                recepteur,
                lumiere,
                &lampes,
                &mut transforms,
                &mut visibilites,
                &mut commands,
            );
            if anime {
                actifs.insert(id);
            } else {
                actifs.remove(&id);
            }
        } else if let Some(&noeud) = panneaux.get(&id) {
            // Panneau ouvert (une ligne chez le client, avec ou sans détail) : nœud masqué.
            let visibilite = if recepteur.ligne(id).is_some() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            montrer(noeud, visibilite, &mut visibilites);
        }
    }
}

/// Déplace les pièces des objets cassés : pose reçue, lissée.
fn animer(
    temps: Res<Time>,
    reglages: Res<ReglagesRenduDestruction>,
    etat: Res<EtatClient>,
    mut liaisons: ResMut<Liaisons>,
    mut compteurs: ResMut<CompteursRendu>,
    mut transforms: Query<&mut Transform>,
) {
    let maintenant = temps.elapsed_secs_f64();
    let retard = retard_valide(reglages.retard_lissage_s);
    let Liaisons { objets, actifs, .. } = &mut *liaisons;
    let mut deplacees = 0;
    let mut finis = Vec::new();
    for &id in actifs.iter() {
        let (Some(objet), Some(ligne)) = (objets.get_mut(&id), etat.0.ligne(id)) else {
            finis.push(id);
            continue;
        };
        let Ok(racine) = transforms.get(objet.racine).copied() else {
            finis.push(id);
            continue;
        };
        if deplacees + objet.pieces.len() > PIECES_PAR_IMAGE_MAX {
            compteurs.pieces_reportees = compteurs
                .pieces_reportees
                .saturating_add(objet.pieces.len() as u64);
            continue;
        }
        let mut en_cours = false;
        let mut entier = Deplacement::NUL;
        for piece in objet.pieces.iter_mut().filter(|piece| !piece.inverse) {
            let libre = match ligne.morceaux.get(&piece.numero) {
                Some(EtatMorceau::Libre) => true,
                Some(EtatMorceau::Endormi(_)) => false,
                Some(EtatMorceau::Retire) | None => continue,
            };
            let source = etat.0.pose(id, piece.numero);
            if piece
                .poses
                .back()
                .is_none_or(|derniere| derniere.source != source)
            {
                if piece.poses.len() >= POSES_GARDEES {
                    piece.poses.pop_front();
                }
                piece.poses.push_back(Echantillon {
                    t: maintenant,
                    source,
                    deplacement: source
                        .as_ref()
                        .map_or(Deplacement::NUL, |pose| Deplacement::depuis(pose, &racine)),
                });
            }
            let (deplacement, atteinte) = lisser(&mut piece.poses, maintenant - retard, retard);
            en_cours |= libre || !atteinte;
            piece.ecrire(deplacement, &mut transforms);
            if piece.numero == PIECE_ENTIERE {
                entier = deplacement;
            }
            deplacees += 1;
        }
        for piece in objet.pieces.iter().filter(|piece| piece.inverse) {
            piece.ecrire(entier.inverse(), &mut transforms);
            deplacees += 1;
        }
        if !en_cours {
            finis.push(id);
        }
    }
    for id in finis {
        actifs.remove(&id);
    }
    compteurs.pieces_deplacees = deplacees;
    compteurs.objets_animes = actifs.len();
}

// ---------------------------------------------------------------------------------------------------------
// Lumière
// ---------------------------------------------------------------------------------------------------------

/// Intensité Bevy d'un spot qui envoie `lumens` dans son cône de demi-angle `demi_angle_rad` : Bevy compte
/// l'intensité d'un spot comme celle d'une source qui éclaire dans toutes les directions. Même calcul que
/// `mcf_editor/src/conception/lampes.rs`.
pub fn intensite_spot(lumens: f32, demi_angle_rad: f32) -> f32 {
    let angle = demi_angle_rad.clamp(0.01, std::f32::consts::FRAC_PI_2);
    lumens / ((1.0 - bevy::math::ops::cos(angle)) * 0.5)
}

/// Pose la lumière de la fiche sur le nœud `socket` (`SOCK_LUMIERE`) : le faisceau suit −Z du socket.
fn poser_lampe(commands: &mut Commands, socket: Entity, id: Id, fiche: &LumiereFiche) -> Entity {
    let couleur = if fiche.chaude {
        Color::srgb(1.0, 0.82, 0.6)
    } else {
        Color::srgb(0.92, 0.95, 1.0)
    };
    let mut lampe = commands.spawn((
        Name::new("Lampe de fiche"),
        LampeDeFiche(id),
        AllumageDeNuit::Lampadaire,
        Transform::IDENTITY,
        Visibility::default(),
        ChildOf(socket),
    ));
    match fiche.demi_angle_rad {
        Some(angle) => {
            let intensite = intensite_spot(fiche.lumens, angle);
            lampe.insert((
                SpotLight {
                    intensity: intensite,
                    range: fiche.portee_m,
                    radius: 0.15,
                    color: couleur,
                    outer_angle: angle,
                    inner_angle: angle * 0.4,
                    shadow_maps_enabled: false,
                    ..default()
                },
                LumiereLocale::new(intensite)
                    .fondu(FONDU_M[0], FONDU_M[1])
                    .avec_ombre(),
            ));
        }
        None => {
            lampe.insert((
                PointLight {
                    intensity: fiche.lumens,
                    range: fiche.portee_m,
                    radius: 0.2,
                    color: couleur,
                    shadow_maps_enabled: false,
                    ..default()
                },
                LumiereLocale::new(fiche.lumens)
                    .fondu(FONDU_M[0], FONDU_M[1])
                    .avec_ombre(),
            ));
        }
    }
    lampe.id()
}

// ---------------------------------------------------------------------------------------------------------
// Éclats
// ---------------------------------------------------------------------------------------------------------

/// Suite pseudo-aléatoire des éclats (SplitMix64) : la même chez tous les clients pour une même graine.
struct Alea(u64);

impl Alea {
    fn suivant(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    }

    /// Nombre dans `[0, 1[`.
    fn unite(&mut self) -> f32 {
        (self.suivant() >> 40) as f32 / (1_u64 << 24) as f32
    }
}

/// Éclat suivant de la suite : l'éclat à sa naissance, et sa taille (m). `force` : facteur de vitesse du choc.
fn tirer_eclat(alea: &mut Alea, force: f32) -> (Eclat, f32) {
    let cap = alea.unite() * std::f32::consts::TAU;
    let (sinus, cosinus) = bevy::math::ops::sin_cos(cap);
    let a_plat = (1.0 + 3.0 * alea.unite()) * force;
    let montee = (1.0 + 4.0 * alea.unite()) * force;
    let rotation = Vec3::new(alea.unite() - 0.5, alea.unite() - 0.5, alea.unite() - 0.5) * 12.0;
    let taille = 0.03 + 0.05 * alea.unite();
    (
        Eclat {
            vitesse: Vec3::new(cosinus * a_plat, montee, sinus * a_plat),
            rotation,
            reste_s: VIE_ECLAT_S,
        },
        taille,
    )
}

/// Lit les chocs reçus : les redonne à l'hôte ([`ChocRecu`]) et crée leurs éclats.
#[allow(clippy::too_many_arguments)]
fn eclater(
    mut etat: ResMut<EtatClient>,
    reglages: Res<ReglagesRenduDestruction>,
    mut compteurs: ResMut<CompteursRendu>,
    mut partages: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
    maillages: Option<ResMut<Assets<Mesh>>>,
    materiaux: Option<ResMut<Assets<StandardMaterial>>>,
    en_vie: Query<(), With<Eclat>>,
    mut chocs: MessageWriter<ChocRecu>,
    mut commands: Commands,
) {
    let effets = etat.0.prendre_effets();
    if effets.is_empty() {
        return;
    }
    for effet in &effets {
        chocs.write(ChocRecu(*effet));
    }
    // Application sans rendu : pas d'éclat.
    let (Some(mut maillages), Some(mut materiaux)) = (maillages, materiaux) else {
        return;
    };
    let (maillage, materiau) = partages.get_or_insert_with(|| {
        (
            maillages.add(Cuboid::new(1.0, 1.0, 1.0)),
            materiaux.add(StandardMaterial {
                base_color: Color::srgb(0.78, 0.84, 0.88),
                perceptual_roughness: 0.25,
                ..default()
            }),
        )
    });
    let mut vivants = en_vie.iter().count();
    for effet in &effets {
        let mut alea = Alea(graine_effet(effet.id, effet.generation));
        let force = if effet.impulsion_ns.is_finite() {
            (effet.impulsion_ns / IMPULSION_REFERENCE_NS).clamp(0.5, 2.0)
        } else {
            1.0
        };
        let origine = Vec3::new(
            effet.position[0] as f32,
            effet.position[1] as f32,
            effet.position[2] as f32,
        );
        for _ in 0..reglages.eclats.par_effet() {
            // La suite avance aussi pour un éclat refusé : le dessin des autres éclats ne change pas.
            let (eclat, taille) = tirer_eclat(&mut alea, force);
            if vivants >= ECLATS_EN_VIE_MAX {
                compteurs.eclats_refuses = compteurs.eclats_refuses.saturating_add(1);
                continue;
            }
            vivants += 1;
            compteurs.eclats_crees = compteurs.eclats_crees.saturating_add(1);
            commands.spawn((
                eclat,
                Mesh3d(maillage.clone()),
                MeshMaterial3d(materiau.clone()),
                Transform::from_translation(origine).with_scale(Vec3::splat(taille)),
                NotShadowCaster,
            ));
        }
    }
}

/// Fait tomber les éclats et retire ceux dont la vie est finie.
fn vivre_eclats(
    temps: Res<Time>,
    mut eclats: Query<(Entity, &mut Eclat, &mut Transform)>,
    mut commands: Commands,
) {
    let dt = temps.delta_secs();
    for (e, mut eclat, mut pose) in &mut eclats {
        eclat.reste_s -= dt;
        if eclat.reste_s <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        eclat.vitesse.y -= GRAVITE_M_S2 * dt;
        pose.translation += eclat.vitesse * dt;
        pose.rotation = (Quat::from_scaled_axis(eclat.rotation * dt) * pose.rotation).normalize();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use core::time::Duration;

    use mcf_monde::Obb;

    use super::*;
    use crate::{
        definition::SocleDefinition,
        etat::{Cause, Rupture, TableEtats},
        fiche::Fiche,
        fixture::{FICHE_LAMPADAIRE, ModeleFixture, SEUIL_VITRINE_NS, boite, facade, lampadaire},
        reseau::{Diffusion, IdClient, Trames},
    };

    /// Numéro de la pièce du lampadaire d'essai (`MORCEAU_1`).
    const MAT: u8 = 1;
    /// Le seul client du serveur d'essai.
    const CLIENT: IdClient = IdClient(1);
    /// Écart toléré d'une position (m) : le pas des trames (0,5 mm) et l'arrondi en `f32`.
    const ECART_M: f32 = 2.0e-3;
    /// Fiche d'un objet cassable sans morceau : il part entier.
    const FICHE_CAISSE: &str = r#"{ "version": 1, "classe": "cassable", "masse_kg": 80, "seuil_rupture_ns": 2000,
                                    "materiau": "metal", "reapparition_s": 600, "degats_vehicule": 0.02 }"#;

    /// Serveur d'essai : table et diffusion vers un client. Le rendu reçoit de vraies trames.
    struct Serveur {
        definition: Definition,
        table: TableEtats,
        diffusion: Diffusion,
        tick: u64,
        trames: Trames,
    }

    impl Serveur {
        /// Serveur du lampadaire d'essai ; le client est en (`x_client`, 0).
        fn new(x_client: f64) -> Self {
            let fiche = Fiche::lire(FICHE_LAMPADAIRE.as_bytes()).unwrap();
            let definition = Definition::lire("essai.glb", fiche, &lampadaire().glb()).unwrap();
            Self::avec(definition, x_client)
        }

        fn avec(definition: Definition, x_client: f64) -> Self {
            let mut diffusion = Diffusion::new();
            diffusion.ajouter_client(CLIENT).unwrap();
            diffusion.placer_client(CLIENT, [x_client, 0.0, 0.0]).unwrap();
            Self {
                definition,
                table: TableEtats::new(),
                diffusion,
                tick: 0,
                trames: Trames::default(),
            }
        }

        fn rupture(&self, x: f64, z: f64) -> Rupture {
            Rupture {
                tick: self.tick + 1,
                impulsion_ns: 8_000.0,
                cause: Some(Cause(7)),
                position: [x, 0.5, z],
                boite_avant: Obb {
                    centre: [x, 4.0, z],
                    axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                    demi: [0.2, 4.0, 0.2],
                },
                boite_apres: None,
            }
        }

        /// Casse l'objet `id`, posé en (`x`, `z`).
        fn casser(&mut self, id: Id, x: f64, z: f64) {
            let rupture = self.rupture(x, z);
            self.table.casser(id, &self.definition, &rupture).unwrap();
        }

        /// Change l'état de la pièce `numero` de l'objet `id`.
        fn changer(&mut self, id: Id, numero: u8, etat: EtatMorceau) {
            let generation = self.table.ligne(id).unwrap().generation;
            self.table.changer_morceau(id, generation, numero, etat).unwrap();
        }

        fn remettre(&mut self, id: Id) {
            self.table.remettre(id, self.tick + 1, |_, _| true).unwrap();
        }

        /// Un pas du serveur, puis le client lit ses trames : fiable, poses, effets.
        fn pas(&mut self, poses: &[(Id, u8, PoseMorceau)], app: &mut App) {
            self.tick += 1;
            let publication = self.table.publier();
            self.diffusion
                .apres_pas(self.tick, &publication, &self.table, poses.iter().copied());
            self.diffusion
                .trames(CLIENT, &self.table, &mut self.trames)
                .unwrap();
            let mut etat = app.world_mut().resource_mut::<EtatClient>();
            for trame in [&self.trames.fiable, &self.trames.poses, &self.trames.effets] {
                if !trame.is_empty() {
                    etat.0.recevoir(trame).unwrap();
                }
            }
        }
    }

    /// Application sans fenêtre ni GPU : l'horloge avance à la main ([`avancer`]).
    fn appli() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_plugins(McfDestructionRenduPlugin);
        app
    }

    /// Avance l'horloge de `secondes`, puis fait une image.
    fn avancer(app: &mut App, secondes: f64) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f64(secondes));
        app.update();
    }

    /// Pose le modèle d'essai comme `McfBatiPlugin` : racine posée, entité de scène, nœuds numérotés dans l'ordre
    /// du fichier. Rend la racine et les entités des nœuds.
    fn poser_modele(
        app: &mut App,
        modele: &ModeleFixture,
        pose: Transform,
        identite: impl Bundle,
    ) -> (Entity, Vec<Entity>) {
        let monde = app.world_mut();
        let racine = monde.spawn((identite, pose, Visibility::default())).id();
        let scene = monde
            .spawn((
                Name::new("Scene0"),
                Transform::IDENTITY,
                Visibility::default(),
                ChildOf(racine),
            ))
            .id();
        let mut noeuds: Vec<Entity> = Vec::new();
        for (k, noeud) in modele.noeuds.iter().enumerate() {
            let parent = noeud.parent.map_or(scene, |p| noeuds[p]);
            let e = monde
                .spawn((
                    Name::new(noeud.nom.clone()),
                    NoeudModele(k),
                    Transform {
                        translation: Vec3::from_array(noeud.translation),
                        rotation: Quat::from_array(noeud.rotation),
                        scale: Vec3::from_array(noeud.echelle),
                    },
                    Visibility::default(),
                    ChildOf(parent),
                ))
                .id();
            noeuds.push(e);
        }
        (racine, noeuds)
    }

    /// Déclare le lampadaire d'essai `id` au rendu.
    fn declarer(app: &mut App, id: Id, definition: &Definition) {
        let mut modeles = app.world_mut().resource_mut::<ModelesCassables>();
        modeles.definir("lampadaire", definition.clone());
        assert!(modeles.poser(id, "lampadaire"));
    }

    /// Pose de l'entité `e` dans le monde : produit des poses locales jusqu'en haut de l'arbre.
    fn pose_monde(app: &App, e: Entity) -> Affine3A {
        let monde = app.world();
        let mut pose = Affine3A::IDENTITY;
        let mut suivante = Some(e);
        while let Some(n) = suivante {
            pose = monde.get::<Transform>(n).unwrap().compute_affine() * pose;
            suivante = monde.get::<ChildOf>(n).map(ChildOf::parent);
        }
        pose
    }

    fn visibilite(app: &App, e: Entity) -> Visibility {
        *app.world().get::<Visibility>(e).unwrap()
    }

    fn compteurs(app: &App) -> CompteursRendu {
        *app.world().resource::<CompteursRendu>()
    }

    /// Lumières de fiche en vie.
    fn lampes(app: &mut App) -> Vec<Entity> {
        let mut q = app.world_mut().query_filtered::<Entity, With<LampeDeFiche>>();
        q.iter(app.world()).collect()
    }

    fn nombre_eclats(app: &mut App) -> usize {
        let mut q = app.world_mut().query_filtered::<(), With<Eclat>>();
        q.iter(app.world()).count()
    }

    fn proche(a: Vec3, b: Vec3) -> bool {
        (a - b).length() <= ECART_M
    }

    /// Pose en `position`, sans rotation.
    fn pose_droite(position: [f64; 3]) -> PoseMorceau {
        PoseMorceau {
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
        }
    }

    /// Indice du nœud `nom` du lampadaire d'essai.
    fn noeud(nom: &str) -> usize {
        lampadaire().indice(nom).unwrap()
    }

    /// Critère « état appliqué dans l'image d'apparition » : le client connaît déjà la rupture et le sommeil ; le
    /// modèle apparaît ; à la première image, le mât est à sa pose finale et la lumière n'existe pas.
    #[test]
    fn etat_connu_applique_dans_l_image_d_apparition() {
        let id = Id(7);
        let mut serveur = Serveur::new(0.0);
        let mut app = appli();
        declarer(&mut app, id, &serveur.definition);
        serveur.casser(id, 10.0, 5.0);
        serveur.pas(&[], &mut app);
        // Mât couché : quart de tour autour de Z.
        let finale = PoseMorceau {
            position: [12.0, 0.0, 5.0],
            rotation: [
                0.0,
                0.0,
                std::f32::consts::FRAC_1_SQRT_2,
                std::f32::consts::FRAC_1_SQRT_2,
            ],
        };
        serveur.changer(id, MAT, EtatMorceau::Endormi(finale));
        serveur.pas(&[], &mut app);
        // Modèle pas encore affiché : rien à faire, rien ne panique.
        avancer(&mut app, 1.0);
        assert_eq!(compteurs(&app).objets_lies, 0);

        let (_, noeuds) = poser_modele(
            &mut app,
            &lampadaire(),
            Transform::from_xyz(10.0, 0.0, 5.0),
            ModeleDecor(id),
        );
        app.update();
        assert_eq!(compteurs(&app).objets_lies, 1);
        // Pose finale × place du nœud dans le modèle (0,3 m au-dessus de l'origine).
        let rotation = Quat::from_array(finale.rotation);
        let attendue = Affine3A::from_rotation_translation(rotation, Vec3::new(12.0, 0.0, 5.0))
            * Affine3A::from_translation(Vec3::new(0.0, 0.3, 0.0));
        let mat = pose_monde(&app, noeuds[noeud("MORCEAU_1")]);
        assert!(
            proche(mat.translation.into(), attendue.translation.into()),
            "mât en {:?}, attendu en {:?}",
            mat.translation,
            attendue.translation
        );
        let haut = mat.transform_vector3(Vec3::Y);
        assert!(proche(haut, rotation * Vec3::Y), "haut du mât : {haut:?}");
        // Le socle n'a pas bougé, et aucune lumière n'a été posée.
        let socle = pose_monde(&app, noeuds[noeud("SOCLE")]);
        assert!(proche(socle.translation.into(), Vec3::new(10.0, 0.0, 5.0)));
        assert!(lampes(&mut app).is_empty());
        assert_eq!(
            visibilite(&app, noeuds[noeud("MORCEAU_1")]),
            Visibility::Inherited
        );
    }

    /// Pièce libre : elle suit les poses reçues avec le retard, sans saut ; endormie, elle rejoint sa pose finale
    /// et l'objet n'est plus animé. La lumière part à la rupture.
    #[test]
    fn piece_deplacee_lissee_puis_endormie() {
        let id = Id(7);
        let mut serveur = Serveur::new(0.0);
        let mut app = appli();
        declarer(&mut app, id, &serveur.definition);
        // Objet tourné de 1 rad autour de Y : le déplacement est lu dans le repère de la racine.
        let pose = Transform::from_xyz(10.0, 0.0, 5.0).with_rotation(Quat::from_rotation_y(1.0));
        let (_, noeuds) = poser_modele(&mut app, &lampadaire(), pose, ModeleDecor(id));
        let mat = noeuds[noeud("MORCEAU_1")];
        app.update();
        assert_eq!(lampes(&mut app).len(), 1);
        let repos = pose_monde(&app, mat).translation;

        // Rupture : la pièce est libre, sans pose reçue. Elle reste à sa place ; la lumière est retirée.
        serveur.casser(id, 10.0, 5.0);
        serveur.pas(&[], &mut app);
        app.update();
        assert!(lampes(&mut app).is_empty());
        assert!(proche(pose_monde(&app, mat).translation.into(), repos.into()));
        assert_eq!(compteurs(&app).objets_animes, 1);

        // Première pose, 2 m plus loin en Z, 33 ms après la rupture : la pièce affichée n'a pas encore bougé.
        let rotation = pose.rotation.to_array();
        let pose_a = |z: f64| PoseMorceau {
            position: [10.0, 0.0, z],
            rotation,
        };
        serveur.pas(&[(id, MAT, pose_a(7.0))], &mut app);
        avancer(&mut app, 0.033);
        assert!(proche(pose_monde(&app, mat).translation.into(), repos.into()));
        // À la moitié du trajet (instant affiché : 16,5 ms sur 33 ms) : 1 m.
        avancer(&mut app, 0.0835);
        let milieu = Vec3::from(pose_monde(&app, mat).translation) - Vec3::from(repos);
        assert!(
            (milieu.z - 1.0).abs() < 0.02 && milieu.x.abs() < 0.01,
            "milieu : {milieu:?}"
        );
        // Après le retard : la pose reçue. La pièce est libre : l'objet reste animé.
        avancer(&mut app, 0.1);
        let arrivee = Vec3::from(pose_monde(&app, mat).translation) - Vec3::from(repos);
        assert!(proche(arrivee, Vec3::new(0.0, 0.0, 2.0)), "arrivée : {arrivee:?}");
        assert_eq!(compteurs(&app).objets_animes, 1);

        // Sommeil 1 m plus loin : la pièce rejoint la pose finale, puis l'objet n'est plus animé.
        serveur.changer(id, MAT, EtatMorceau::Endormi(pose_a(8.0)));
        serveur.pas(&[], &mut app);
        avancer(&mut app, 0.033);
        assert_eq!(compteurs(&app).objets_animes, 1);
        avancer(&mut app, 0.2);
        let finale = Vec3::from(pose_monde(&app, mat).translation) - Vec3::from(repos);
        assert!(
            proche(finale, Vec3::new(0.0, 0.0, 3.0)),
            "pose finale : {finale:?}"
        );
        assert_eq!(compteurs(&app).objets_animes, 0);
        avancer(&mut app, 1.0);
        assert_eq!(compteurs(&app).pieces_deplacees, 0);
        let apres = Vec3::from(pose_monde(&app, mat).translation) - Vec3::from(repos);
        assert!(proche(apres, Vec3::new(0.0, 0.0, 3.0)));
    }

    /// Pièce retirée : masquée. Objet remis : pose d'origine exacte, pièce visible, lumière reposée.
    #[test]
    fn piece_retiree_masquee_puis_objet_remis() {
        let id = Id(7);
        let mut serveur = Serveur::new(0.0);
        let mut app = appli();
        declarer(&mut app, id, &serveur.definition);
        let (_, noeuds) = poser_modele(
            &mut app,
            &lampadaire(),
            Transform::from_xyz(10.0, 0.0, 5.0),
            ModeleDecor(id),
        );
        let mat = noeuds[noeud("MORCEAU_1")];
        app.update();
        let origine = *app.world().get::<Transform>(mat).unwrap();

        serveur.casser(id, 10.0, 5.0);
        serveur.pas(&[], &mut app);
        serveur.pas(&[(id, MAT, pose_droite([10.0, 0.0, 9.0]))], &mut app);
        avancer(&mut app, 0.5);
        avancer(&mut app, 0.5);
        assert_ne!(*app.world().get::<Transform>(mat).unwrap(), origine);

        serveur.changer(id, MAT, EtatMorceau::Retire);
        serveur.pas(&[], &mut app);
        app.update();
        assert_eq!(visibilite(&app, mat), Visibility::Hidden);
        assert_eq!(visibilite(&app, noeuds[noeud("SOCLE")]), Visibility::Inherited);
        assert_eq!(compteurs(&app).objets_animes, 0);
        assert!(lampes(&mut app).is_empty());

        serveur.remettre(id);
        serveur.pas(&[], &mut app);
        app.update();
        assert_eq!(visibilite(&app, mat), Visibility::Inherited);
        assert_eq!(*app.world().get::<Transform>(mat).unwrap(), origine);
        assert_eq!(lampes(&mut app).len(), 1);
    }

    /// Objet loin du client : ligne du résumé, sans détail. Toutes les pièces sont masquées, le socle reste, la
    /// lumière est retirée.
    #[test]
    fn resume_socle_seul() {
        let id = Id(7);
        // Client à 5 cellules de l'objet : zone du résumé.
        let mut serveur = Serveur::new(500.0);
        let mut app = appli();
        declarer(&mut app, id, &serveur.definition);
        let (_, noeuds) = poser_modele(
            &mut app,
            &lampadaire(),
            Transform::from_xyz(10.0, 0.0, 5.0),
            ModeleDecor(id),
        );
        app.update();
        assert_eq!(lampes(&mut app).len(), 1);

        serveur.casser(id, 10.0, 5.0);
        serveur.pas(&[], &mut app);
        app.update();
        let ligne = app.world().resource::<EtatClient>().0.ligne(id).cloned();
        assert_eq!(ligne.and_then(|l| l.revision), None, "ligne du résumé attendue");
        assert!(app.world().resource::<EtatClient>().0.ligne(id).is_some());
        assert_eq!(visibilite(&app, noeuds[noeud("MORCEAU_1")]), Visibility::Hidden);
        assert_eq!(visibilite(&app, noeuds[noeud("SOCLE")]), Visibility::Inherited);
        assert!(lampes(&mut app).is_empty());
        assert_eq!(compteurs(&app).objets_animes, 0);
    }

    /// La lampe vient de la fiche : spot enfant du socket, réglages de l'éditeur, allumage de nuit.
    #[test]
    fn lampe_posee_par_la_fiche_sur_le_socket() {
        let id = Id(7);
        let serveur = Serveur::new(0.0);
        let mut app = appli();
        declarer(&mut app, id, &serveur.definition);
        let (_, noeuds) = poser_modele(&mut app, &lampadaire(), Transform::IDENTITY, ModeleDecor(id));
        app.update();
        // Une seule lampe, même après d'autres images.
        app.update();
        let lampe = lampes(&mut app);
        assert_eq!(lampe.len(), 1);
        let monde = app.world();
        let e = monde.entity(lampe[0]);
        assert_eq!(e.get::<LampeDeFiche>(), Some(&LampeDeFiche(id)));
        assert_eq!(
            e.get::<ChildOf>().map(ChildOf::parent),
            Some(noeuds[noeud("SOCK_LUMIERE")])
        );
        assert_eq!(e.get::<AllumageDeNuit>(), Some(&AllumageDeNuit::Lampadaire));
        let spot = e.get::<SpotLight>().unwrap();
        assert_eq!(spot.intensity, intensite_spot(9_000.0, 1.0));
        assert_eq!(spot.range, 30.0);
        assert_eq!(spot.outer_angle, 1.0);
        assert!(!spot.shadow_maps_enabled);
        let locale = e.get::<LumiereLocale>().unwrap();
        assert_eq!(locale.fondu_m, Some(FONDU_M));
        assert!(locale.candidate_ombre);
        // Le faisceau (−Z de la lampe) pointe vers le sol.
        let bas = pose_monde(&app, lampe[0]).transform_vector3(Vec3::NEG_Z);
        assert!(proche(bas, Vec3::NEG_Y), "faisceau : {bas:?}");
    }

    /// Vitrine : le panneau ouvert est masqué, l'autre reste ; la remise le montre de nouveau.
    #[test]
    fn vitrine_ouverte_masquee_puis_remise() {
        let batiment = Id(20);
        let modele = facade();
        let (gauche, droite) = (
            modele.indice("VITRE_G").unwrap(),
            modele.indice("VITRE_D").unwrap(),
        );
        let mut serveur = Serveur::new(0.0);
        let mut app = appli();
        {
            let mut modeles = app.world_mut().resource_mut::<ModelesCassables>();
            assert!(modeles.poser_panneau(batiment, gauche));
            assert!(modeles.poser_panneau(batiment, droite));
            assert!(modeles.poser_panneau(batiment, droite));
            assert_eq!(modeles.nombre_panneaux(), 2);
        }
        let (_, noeuds) = poser_modele(
            &mut app,
            &modele,
            Transform::from_xyz(10.0, 0.0, 5.0),
            ModeleBatiment(batiment),
        );
        app.update();
        assert_eq!(compteurs(&app).panneaux_lies, 2);

        let id = id_panneau(batiment, gauche);
        let rupture = serveur.rupture(10.0, 5.0);
        serveur
            .table
            .ouvrir_panneau(id, SEUIL_VITRINE_NS, &rupture)
            .unwrap();
        serveur.pas(&[], &mut app);
        app.update();
        assert_eq!(visibilite(&app, noeuds[gauche]), Visibility::Hidden);
        assert_eq!(visibilite(&app, noeuds[droite]), Visibility::Inherited);

        serveur.remettre(id);
        serveur.pas(&[], &mut app);
        app.update();
        assert_eq!(visibilite(&app, noeuds[gauche]), Visibility::Inherited);
    }

    /// Vitrine déjà ouverte quand le modèle du bâtiment apparaît : masquée dès la première image.
    #[test]
    fn vitrine_ouverte_avant_l_apparition_du_batiment() {
        let batiment = Id(20);
        let modele = facade();
        let gauche = modele.indice("VITRE_G").unwrap();
        let mut serveur = Serveur::new(0.0);
        let mut app = appli();
        app.world_mut()
            .resource_mut::<ModelesCassables>()
            .poser_panneau(batiment, gauche);
        let rupture = serveur.rupture(10.0, 5.0);
        serveur
            .table
            .ouvrir_panneau(id_panneau(batiment, gauche), SEUIL_VITRINE_NS, &rupture)
            .unwrap();
        serveur.pas(&[], &mut app);
        app.update();
        let (_, noeuds) = poser_modele(&mut app, &modele, Transform::IDENTITY, ModeleBatiment(batiment));
        app.update();
        assert_eq!(visibilite(&app, noeuds[gauche]), Visibility::Hidden);
    }

    /// Éclats : nombre par effet selon la qualité, plafond des éclats en vie, aucune ombre, vie bornée ; chaque
    /// choc est redonné à l'hôte.
    #[test]
    fn eclats_plafonnes_sans_ombre_et_bornes_dans_le_temps() {
        let mut serveur = Serveur::new(0.0);
        let mut app = appli();
        app.world_mut().resource_mut::<ReglagesRenduDestruction>().eclats = QualiteEclats::Bas;
        serveur.casser(Id(1), 3.0, 0.0);
        serveur.pas(&[], &mut app);
        app.update();
        assert_eq!(nombre_eclats(&mut app), QualiteEclats::Bas.par_effet());
        assert_eq!(app.world().resource::<Messages<ChocRecu>>().len(), 1);
        avancer(&mut app, f64::from(VIE_ECLAT_S) + 0.1);
        assert_eq!(nombre_eclats(&mut app), 0);

        // Dix ruptures en deux pas (8 effets par pas au plus) : 240 éclats demandés, 192 créés.
        app.world_mut().resource_mut::<ReglagesRenduDestruction>().eclats = QualiteEclats::Haut;
        let avant = compteurs(&app);
        for pas in 0..2_u64 {
            for k in 0..5_u64 {
                let rang = 10 + pas * 5 + k;
                serveur.casser(Id(rang), 3.0 * rang as f64 - 20.0, 0.0);
            }
            serveur.pas(&[], &mut app);
        }
        app.update();
        assert_eq!(nombre_eclats(&mut app), ECLATS_EN_VIE_MAX);
        let apres = compteurs(&app);
        assert_eq!(apres.eclats_crees - avant.eclats_crees, ECLATS_EN_VIE_MAX as u64);
        assert_eq!(
            apres.eclats_refuses - avant.eclats_refuses,
            (10 * QualiteEclats::Haut.par_effet() - ECLATS_EN_VIE_MAX) as u64
        );
        let mut sans_ombre = app
            .world_mut()
            .query_filtered::<(), (With<Eclat>, With<NotShadowCaster>)>();
        assert_eq!(sans_ombre.iter(app.world()).count(), ECLATS_EN_VIE_MAX);
        // Les éclats tombent, puis disparaissent.
        avancer(&mut app, 0.5);
        assert_eq!(nombre_eclats(&mut app), ECLATS_EN_VIE_MAX);
        avancer(&mut app, f64::from(VIE_ECLAT_S));
        assert_eq!(nombre_eclats(&mut app), 0);
    }

    /// Même graine, même dessin : deux clients tirent les mêmes éclats pour le même objet et la même génération.
    #[test]
    fn eclats_identiques_pour_la_meme_graine() {
        let tirer = |id: u64, generation: u16| {
            let mut alea = Alea(graine_effet(Id(id), generation));
            (0..24).map(|_| tirer_eclat(&mut alea, 1.0)).collect::<Vec<_>>()
        };
        assert_eq!(tirer(7, 3), tirer(7, 3));
        assert_ne!(tirer(7, 3), tirer(7, 4));
        for (eclat, taille) in tirer(7, 3) {
            assert!(eclat.vitesse.y > 0.0 && eclat.vitesse.length() < 8.0, "{eclat:?}");
            assert!((0.03..0.08).contains(&taille));
        }
    }

    /// Erreur de contenu : le modèle affiché n'a pas le nœud de la pièce. Un avertissement pour le modèle, pas un
    /// par objet ; la rupture ne panique pas ; le socle reste.
    #[test]
    fn noeud_absent_un_avertissement_sans_panique() {
        let mut serveur = Serveur::new(0.0);
        let mut app = appli();
        let mut socles = Vec::new();
        for (rang, id) in [Id(7), Id(8)].into_iter().enumerate() {
            declarer(&mut app, id, &serveur.definition);
            let pose = Transform::from_xyz(10.0 + 4.0 * rang as f32, 0.0, 5.0);
            let (_, noeuds) = poser_modele(&mut app, &lampadaire(), pose, ModeleDecor(id));
            // Le client a un autre modèle : son nœud `MORCEAU_1` n'est pas celui de la définition.
            app.world_mut()
                .entity_mut(noeuds[noeud("MORCEAU_1")])
                .remove::<NoeudModele>();
            socles.push(noeuds[noeud("SOCLE")]);
        }
        app.update();
        assert_eq!(compteurs(&app).objets_lies, 2);
        assert_eq!(compteurs(&app).avertissements, 1);

        serveur.casser(Id(7), 10.0, 5.0);
        serveur.pas(&[(Id(7), MAT, pose_droite([10.0, 0.0, 7.0]))], &mut app);
        avancer(&mut app, 0.5);
        avancer(&mut app, 0.5);
        assert_eq!(compteurs(&app).avertissements, 1);
        assert_eq!(visibilite(&app, socles[0]), Visibility::Inherited);
        // L'objet cassé perd sa lumière ; l'autre la garde.
        assert_eq!(lampes(&mut app).len(), 1);
    }

    /// Objet sans morceau : il part entier. Tout ce qui est sous la racine suit la pose ; le socle reste à sa place.
    #[test]
    fn objet_entier_deplace_et_socle_garde() {
        let id = Id(7);
        let mut modele = ModeleFixture::default();
        let caisse = modele.ajouter(
            "caisse",
            None,
            [0.0; 3],
            Some(boite([0.0, 0.4, 0.0], [0.3, 0.4, 0.3])),
        );
        modele.ajouter(
            "caisse-col",
            Some(caisse),
            [0.0; 3],
            Some(boite([0.0, 0.4, 0.0], [0.3, 0.4, 0.3])),
        );
        let fiche = Fiche::lire(FICHE_CAISSE.as_bytes()).unwrap();
        let definition = Definition::lire("caisse.glb", fiche, &modele.glb()).unwrap();
        assert!(definition.morceaux.is_empty());
        // Le modèle affiché a un nœud de plus, déclaré comme socle au rendu.
        let socle = modele.ajouter("SOCLE", Some(caisse), [0.0, 0.0, 0.5], None);
        let avec_socle = Definition {
            socle: Some(SocleDefinition {
                noeud: socle,
                boite: None,
            }),
            ..definition.clone()
        };

        let mut serveur = Serveur::avec(definition, 0.0);
        let mut app = appli();
        {
            let mut modeles = app.world_mut().resource_mut::<ModelesCassables>();
            modeles.definir("caisse", avec_socle);
            assert!(modeles.poser(id, "caisse"));
            assert!(!modeles.poser(Id(8), "inconnu"));
        }
        let (_, noeuds) = poser_modele(
            &mut app,
            &modele,
            Transform::from_xyz(10.0, 0.0, 5.0),
            ModeleDecor(id),
        );
        app.update();
        let socle_avant = pose_monde(&app, noeuds[socle]).translation;

        serveur.casser(id, 10.0, 5.0);
        serveur.pas(&[], &mut app);
        serveur.pas(&[(id, PIECE_ENTIERE, pose_droite([10.0, 0.0, 7.0]))], &mut app);
        avancer(&mut app, 0.5);
        avancer(&mut app, 0.5);
        let caisse_apres = pose_monde(&app, noeuds[caisse]).translation;
        assert!(
            proche(caisse_apres.into(), Vec3::new(10.0, 0.0, 7.0)),
            "caisse : {caisse_apres:?}"
        );
        let socle_apres = pose_monde(&app, noeuds[socle]).translation;
        assert!(
            proche(socle_apres.into(), socle_avant.into()),
            "socle : {socle_apres:?}, avant : {socle_avant:?}"
        );

        // Objet retiré : tout est masqué, sauf le socle.
        serveur.changer(id, PIECE_ENTIERE, EtatMorceau::Retire);
        serveur.pas(&[], &mut app);
        app.update();
        assert_eq!(visibilite(&app, noeuds[socle]), Visibility::Visible);
        let scene = app.world().get::<ChildOf>(noeuds[caisse]).unwrap().parent();
        assert_eq!(visibilite(&app, scene), Visibility::Hidden);
    }

    /// Modèle retiré du monde (chunk sorti), puis reposé : le rendu oublie l'ancien et applique l'état au neuf.
    #[test]
    fn modele_recharge_garde_l_etat() {
        let id = Id(7);
        let mut serveur = Serveur::new(0.0);
        let mut app = appli();
        declarer(&mut app, id, &serveur.definition);
        let pose = Transform::from_xyz(10.0, 0.0, 5.0);
        let (racine, _) = poser_modele(&mut app, &lampadaire(), pose, ModeleDecor(id));
        app.update();
        serveur.casser(id, 10.0, 5.0);
        serveur.pas(&[], &mut app);
        serveur.changer(id, MAT, EtatMorceau::Endormi(pose_droite([10.0, 0.0, 8.0])));
        serveur.pas(&[], &mut app);
        avancer(&mut app, 0.5);
        avancer(&mut app, 0.5);

        app.world_mut().entity_mut(racine).despawn();
        app.update();
        assert_eq!(compteurs(&app).objets_lies, 0);

        let (_, noeuds) = poser_modele(&mut app, &lampadaire(), pose, ModeleDecor(id));
        app.update();
        assert_eq!(compteurs(&app).objets_lies, 1);
        let mat = pose_monde(&app, noeuds[noeud("MORCEAU_1")]).translation;
        assert!(proche(mat.into(), Vec3::new(10.0, 0.3, 8.0)), "mât : {mat:?}");
        assert!(lampes(&mut app).is_empty());
    }

    /// Le lissage ne saute jamais : poses régulières, puis un trou plus long que le retard.
    #[test]
    fn lissage_continu_meme_apres_un_trou() {
        let echantillon = |t: f64, x: f32| Echantillon {
            t,
            source: Some(pose_droite([f64::from(x), 0.0, 0.0])),
            deplacement: Deplacement {
                rotation: Quat::IDENTITY,
                translation: Vec3::new(x, 0.0, 0.0),
            },
        };
        let retard = 0.1;
        // Poses à 30 Hz pendant 0,2 s, trou de 1 s, puis une pose.
        let mut arrivees: Vec<Echantillon> = (0..=6)
            .map(|k| echantillon(f64::from(k) / 30.0, k as f32 * 0.1))
            .collect();
        arrivees.push(echantillon(1.2, 2.0));
        let mut poses = VecDeque::new();
        let mut suivante = 0;
        let mut avant = 0.0_f32;
        let mut atteinte = false;
        for image in 0..=1_500 {
            let maintenant = f64::from(image) * 0.001;
            while suivante < arrivees.len() && arrivees[suivante].t <= maintenant {
                poses.push_back(arrivees[suivante]);
                suivante += 1;
            }
            let (d, fin) = lisser(&mut poses, maintenant - retard, retard);
            let x = d.translation.x;
            // Vitesse maximale : 1,4 m en 0,1 s après le trou, soit 14 mm par image de 1 ms.
            assert!(
                (x - avant).abs() <= 0.0145,
                "saut de {avant} à {x} à {maintenant} s"
            );
            assert!(x >= avant - 1e-6, "retour en arrière à {maintenant} s");
            // Pendant le trou, la pièce attend à la dernière pose : pas d'extrapolation.
            if (0.31..1.2).contains(&maintenant) {
                assert!((x - 0.6).abs() < 1e-5, "extrapolation à {maintenant} s : {x}");
            }
            avant = x;
            atteinte = fin;
        }
        assert!((avant - 2.0).abs() < 1e-5);
        assert!(atteinte);
        assert_eq!(poses.len(), 1);
    }

    /// Le déplacement est lu dans le repère de la racine posée : rotation et échelle de l'objet comprises.
    #[test]
    fn deplacement_dans_le_repere_de_la_racine() {
        let racine = Transform::from_xyz(10.0, 0.0, 5.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))
            .with_scale(Vec3::splat(2.0));
        let rotation = racine.rotation.to_array();
        // Pièce qui n'a pas bougé : la pose de l'objet.
        let nul = Deplacement::depuis(
            &PoseMorceau {
                position: [10.0, 0.0, 5.0],
                rotation,
            },
            &racine,
        );
        assert!(nul.translation.length() < 1e-5, "{nul:?}");
        assert!((nul.rotation * Vec3::X - Vec3::X).length() < 1e-4, "{nul:?}");
        // 3 m vers +X du monde : +Z de la racine (quart de tour autour de Y), divisé par l'échelle.
        let d = Deplacement::depuis(
            &PoseMorceau {
                position: [13.0, 0.0, 5.0],
                rotation,
            },
            &racine,
        );
        assert!(
            (d.translation - Vec3::new(0.0, 0.0, 1.5)).length() < 1e-4,
            "{d:?}"
        );
        let retour = d.inverse();
        assert!((retour.translation + d.translation).length() < 1e-4);
        assert_eq!(retard_valide(f32::NAN), f64::from(RETARD_LISSAGE_S));
        assert_eq!(retard_valide(-1.0), 0.0);
        assert_eq!(retard_valide(9.0), f64::from(RETARD_LISSAGE_MAX_S));
    }
}

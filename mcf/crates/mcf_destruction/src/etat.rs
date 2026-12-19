//! État des objets du décor, décidé par le serveur (`destruction.md` § 4.1 et § 4.3).
//!
//! Le monde reste immuable. L'état cassé est une couche à part : la [`TableEtats`]. Un objet au repos n'a pas de
//! ligne dans la table : il est une donnée de la carte. La ligne naît à la rupture et disparaît à la remise.
//!
//! Règles :
//! - **Le serveur décide.** [`TableEtats::casser`] refuse un choc sous le seuil de la fiche, un objet qui n'est pas
//!   `cassable` et un objet déjà cassé. Un refus ne change rien et n'écrit aucun événement.
//! - **Table bornée** (Q-E11) : [`LIGNES_MAX`] lignes. Table pleine : toute nouvelle rupture est refusée, l'objet
//!   se comporte comme un objet `fixe`. Aucune ligne n'est perdue : une ligne part seulement par
//!   [`TableEtats::remettre`], place libre vérifiée. Les refus sont comptés ([`TableEtats::ruptures_refusees`]).
//! - **Génération** : compteur de la table, sur 16 bits. Il avance à chaque remise. Une ligne prend la valeur du
//!   compteur à sa naissance : deux vies du même objet n'ont jamais la même génération. Un ordre qui porte une
//!   ancienne génération est refusé.
//! - **Révision** : 1 à la naissance de la ligne, puis + 1 à chaque changement de la ligne.
//! - **Comparaison** : [`Version::remplace`], en arithmétique circulaire. Les compteurs peuvent reboucler.
//! - **Une publication par pas fixe** : [`TableEtats::publier`] rend les événements neutres et les objets modifiés
//!   du pas. État, collision et fonctions changent ensemble.
//! - **Ordre fixe** : lignes triées par `Id`, pièces par numéro, objets modifiés par `Id`. Les événements gardent
//!   l'ordre des appels : l'appelant traite les objets dans un ordre fixe.
//! - **Événements neutres** : ils ne portent aucune notion de jeu ni de rendu. Le jeu, le réseau et le rendu les
//!   lisent.
//!
//! La géométrie dans le repère du monde vient de l'appelant (module [`crate::obstacles`]) : la table ne connaît
//! pas la place de l'objet sur la carte. Elle garde les deux boîtes de la rupture pour la remise.

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
};

use mcf_carte::Id;
use mcf_monde::Obb;
use thiserror::Error;

use crate::{definition::Definition, fiche::Classe};

/// Nombre maximal de lignes de la table (Q-E11).
pub const LIGNES_MAX: usize = 20_000;
/// Nombre maximal d'événements en attente de publication. Au-delà, rupture et remise sont refusées jusqu'à la
/// publication suivante : le travail d'un pas fixe est borné.
pub const EVENEMENTS_MAX: usize = 4_096;
/// Numéro de la pièce d'un objet `cassable` sans morceau : l'objet part entier.
pub const PIECE_ENTIERE: u8 = 0;
/// Numéro de la seule pièce d'un panneau cassable (vitrine d'un bâtiment, [`TableEtats::ouvrir_panneau`]).
pub const PIECE_PANNEAU: u8 = 1;

/// Événements d'une rupture, ou d'une remise, au plus.
const EVENEMENTS_PAR_TRANSITION: usize = 3;
/// Écart toléré entre la norme d'une rotation et 1.
const TOLERANCE_ROTATION: f32 = 1e-3;

/// État d'un objet du décor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EtatObjet {
    /// État de la carte : aucune ligne dans la table.
    Intact = 0,
    /// Ancrage cédé : les pièces sont détachées, le socle reste.
    Casse = 1,
}

impl EtatObjet {
    /// Code de l'état sur le réseau.
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// État de ce code. `None` : code inconnu.
    pub const fn depuis_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Intact),
            1 => Some(Self::Casse),
            _ => None,
        }
    }
}

/// Version de l'état d'un objet : génération, puis révision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Version {
    /// Génération : valeur du compteur de remises de la table à la naissance de la ligne.
    pub generation: u16,
    /// Révision : 1 à la naissance de la ligne, + 1 à chaque changement. 0 : objet intact.
    pub revision: u16,
}

impl Version {
    /// `self` remplace-t-elle la version `connue` ? Oui si sa génération est plus récente, ou si la génération est
    /// la même et sa révision plus récente. Doublon et ancienne version : non.
    ///
    /// « Plus récent » est compté en arithmétique circulaire : un écart de 1 à 32 767. Les compteurs peuvent donc
    /// reboucler. La règle est exacte si moins de 32 768 changements séparent les deux versions.
    pub const fn remplace(self, connue: Self) -> bool {
        if self.generation == connue.generation {
            plus_recent(self.revision, connue.revision)
        } else {
            plus_recent(self.generation, connue.generation)
        }
    }
}

/// `a` est-il plus récent que `b` (écart circulaire de 1 à 32 767) ?
const fn plus_recent(a: u16, b: u16) -> bool {
    let ecart = a.wrapping_sub(b);
    ecart != 0 && ecart < 0x8000
}

/// Pose d'une pièce endormie, repère du monde.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseMorceau {
    /// Position de l'origine de la pièce (m).
    pub position: [f64; 3],
    /// Rotation : quaternion unitaire `[x, y, z, w]`.
    pub rotation: [f32; 4],
}

impl PoseMorceau {
    fn verifier(&self) -> Result<(), ErreurEtat> {
        if !self.position.iter().all(|x| x.is_finite()) {
            return Err(ErreurEtat::ValeurRefusee("position de la pièce"));
        }
        let norme2: f32 = self.rotation.iter().map(|x| x * x).sum();
        // Un nombre non fini rend la comparaison fausse : il est refusé aussi.
        if (norme2 - 1.0).abs() <= 2.0 * TOLERANCE_ROTATION {
            Ok(())
        } else {
            Err(ErreurEtat::ValeurRefusee("rotation de la pièce"))
        }
    }
}

/// État d'une pièce détachée.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EtatMorceau {
    /// Corps libre : le serveur le simule. Sa pose passe par les messages de pose, pas par la table.
    Libre,
    /// Corps endormi à sa pose finale.
    Endormi(PoseMorceau),
    /// Pièce retirée du monde. Elle revient seulement avec la remise de l'objet.
    Retire,
}

/// Ligne de la table : état d'un objet cassé.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Ligne {
    /// Génération de la ligne.
    pub generation: u16,
    /// Révision de la ligne.
    pub revision: u16,
    /// Tick du serveur à la rupture. Il donne l'âge de la ligne (délai de réapparition de la fiche).
    pub tick_rupture: u64,
    /// Boîte de collision de l'objet intact (repère du monde) : la place à retrouver libre pour la remise.
    pub boite_intacte: Obb,
    /// Boîte de collision qui reste après la rupture (repère du monde) : le socle, s'il en a une.
    pub boite_cassee: Option<Obb>,
    /// L'objet porte une lampe : la rupture la coupe, la remise la rétablit.
    pub lumiere: bool,
    /// Pièces détachées, triées par numéro : les `MORCEAU_<n>` du modèle, ou [`PIECE_ENTIERE`] seule.
    pub morceaux: BTreeMap<u8, EtatMorceau>,
}

impl Ligne {
    /// Version de la ligne.
    pub const fn version(&self) -> Version {
        Version {
            generation: self.generation,
            revision: self.revision,
        }
    }
}

/// Auteur d'un choc : identifiant réseau du véhicule ou du personnage. Opaque pour le moteur : le jeu retrouve le
/// conducteur depuis le véhicule (Q-E7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cause(pub u64);

/// Fonction d'un objet, coupée par la rupture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fonction {
    /// Éclairage : lampes des `SOCK_LUMIERE`.
    Lumiere,
}

/// Événement neutre. Les boîtes et les positions sont dans le repère du monde.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "événements de courte vie, EVENEMENTS_MAX au plus (environ 1 Mo) : une allocation par boîte coûte plus"
)]
pub enum Evenement {
    /// Un objet a cédé (Q-E7).
    ObjetCasse {
        /// Objet.
        id: Id,
        /// Tick du serveur.
        tick: u64,
        /// Impulsion du choc (N·s).
        impulsion_ns: f32,
        /// Auteur du choc, s'il est connu.
        cause: Option<Cause>,
        /// Point du choc (m).
        position: [f64; 3],
    },
    /// La collision d'un objet a changé. Le changement vaut pour le même pas fixe.
    CollisionChangee {
        /// Objet.
        id: Id,
        /// Boîte avant le changement. `None` : pas de collision.
        boite_avant: Option<Obb>,
        /// Boîte après le changement. `None` : plus de collision.
        boite_apres: Option<Obb>,
    },
    /// Une fonction de l'objet est coupée.
    FonctionCoupee {
        /// Objet.
        id: Id,
        /// Fonction coupée.
        fonction: Fonction,
    },
    /// Une fonction de l'objet est rétablie.
    FonctionRetablie {
        /// Objet.
        id: Id,
        /// Fonction rétablie.
        fonction: Fonction,
    },
    /// Un objet est revenu à l'état de la carte. Ses pièces détachées sont à retirer.
    ObjetRemis {
        /// Objet.
        id: Id,
        /// Tick du serveur.
        tick: u64,
        /// Génération de la table après la remise : tout ordre d'une génération plus ancienne est périmé.
        generation: u16,
    },
}

/// Données d'une rupture, données par l'appelant. Positions et boîtes dans le repère du monde.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rupture {
    /// Tick du serveur.
    pub tick: u64,
    /// Impulsion du choc (N·s) : un seul contact (Q-E14).
    pub impulsion_ns: f32,
    /// Auteur du choc, s'il est connu.
    pub cause: Option<Cause>,
    /// Point du choc (m).
    pub position: [f64; 3],
    /// Boîte de collision de l'objet intact.
    pub boite_avant: Obb,
    /// Boîte de collision qui reste : celle du socle, s'il en a une.
    pub boite_apres: Option<Obb>,
}

impl Rupture {
    fn verifier(&self) -> Result<(), ErreurEtat> {
        if !self.impulsion_ns.is_finite() {
            return Err(ErreurEtat::ValeurRefusee("impulsion du choc"));
        }
        if !self.position.iter().all(|x| x.is_finite()) {
            return Err(ErreurEtat::ValeurRefusee("point du choc"));
        }
        if !boite_finie(&self.boite_avant) || !self.boite_apres.as_ref().is_none_or(boite_finie) {
            return Err(ErreurEtat::ValeurRefusee("boîte de collision"));
        }
        Ok(())
    }
}

fn boite_finie(boite: &Obb) -> bool {
    boite
        .centre
        .iter()
        .chain(boite.axes.iter().flatten())
        .chain(&boite.demi)
        .all(|x| x.is_finite())
}

/// Refus d'un ordre donné à la table. Un refus ne change rien : ni ligne, ni événement. Seul le refus
/// [`ErreurEtat::TablePleine`] avance un compteur.
#[derive(Debug, Clone, Copy, PartialEq, Error)]
pub enum ErreurEtat {
    /// L'objet n'est pas de la classe `cassable`.
    #[error("objet de classe « {} » : il ne casse pas", .0.nom())]
    PasCassable(Classe),
    /// L'objet est déjà cassé.
    #[error("objet déjà cassé")]
    DejaCasse,
    /// Le choc est sous le seuil de rupture de la fiche.
    #[error("choc de {impulsion_ns} N·s, sous le seuil de rupture de {seuil_ns} N·s")]
    SousLeSeuil {
        /// Impulsion du choc (N·s).
        impulsion_ns: f32,
        /// Seuil de la fiche (N·s).
        seuil_ns: f32,
    },
    /// Une valeur donnée n'est pas un nombre fini, ou une rotation n'est pas unitaire.
    #[error("valeur refusée : {0}")]
    ValeurRefusee(&'static str),
    /// Les événements en attente ont atteint [`EVENEMENTS_MAX`].
    #[error("trop d'événements en attente de publication (plafond : {plafond})", plafond = EVENEMENTS_MAX)]
    PublicationPleine,
    /// La table a atteint son plafond de lignes : l'objet reste intact, comme un objet `fixe`.
    #[error("table des objets modifiés pleine ({0} lignes) : rupture refusée")]
    TablePleine(usize),
    /// L'objet est intact : il n'a pas de ligne.
    #[error("objet intact : aucun état à changer")]
    ObjetIntact,
    /// L'ordre porte une génération qui n'est pas celle de la ligne.
    #[error("génération {recue} périmée (génération de la ligne : {courante})")]
    GenerationPerimee {
        /// Génération de l'ordre.
        recue: u16,
        /// Génération de la ligne.
        courante: u16,
    },
    /// La ligne n'a pas de pièce de ce numéro.
    #[error("pièce {0} inconnue pour cet objet")]
    MorceauInconnu(u8),
    /// La pièce est retirée : elle ne change plus avant la remise de l'objet.
    #[error("pièce {0} retirée : elle revient seulement avec la remise de l'objet")]
    MorceauRetire(u8),
    /// La place de l'objet intact n'est pas libre (Q-E8).
    #[error("place de l'objet occupée")]
    PlaceOccupee,
}

/// Publication d'un pas fixe.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Publication {
    /// Événements neutres, dans l'ordre des appels.
    pub evenements: Vec<Evenement>,
    /// Objets dont l'état a changé pendant le pas (ligne née, changée ou supprimée), triés par `Id`. Le réseau
    /// envoie l'état de ces objets.
    pub modifies: Vec<Id>,
    /// Ruptures refusées pendant le pas parce que la table est pleine. L'appelant écrit un avertissement au
    /// journal si ce nombre n'est pas zéro : un seul message par pas, quel que soit le nombre de refus.
    pub ruptures_refusees: u32,
}

impl Publication {
    /// Rien n'a changé pendant le pas. Les ruptures refusées ne sont pas des changements.
    pub fn is_empty(&self) -> bool {
        self.evenements.is_empty() && self.modifies.is_empty()
    }
}

/// Table des objets modifiés, tenue par le serveur.
#[derive(Debug, Clone, PartialEq)]
pub struct TableEtats {
    plafond: usize,
    /// Compteur de remises.
    generation: u16,
    lignes: BTreeMap<Id, Ligne>,
    evenements: Vec<Evenement>,
    modifies: BTreeSet<Id>,
    /// Ruptures refusées parce que la table est pleine, depuis la création de la table.
    refus_table_pleine: u64,
    /// Les mêmes, depuis la publication d'avant.
    refus_du_pas: u32,
}

impl Default for TableEtats {
    fn default() -> Self {
        Self::new()
    }
}

impl TableEtats {
    /// Table vide, de [`LIGNES_MAX`] lignes au plus.
    pub fn new() -> Self {
        Self::avec_plafond(LIGNES_MAX)
    }

    /// Table vide, de `plafond` lignes au plus. Le plafond est ramené entre 1 et [`LIGNES_MAX`].
    pub fn avec_plafond(plafond: usize) -> Self {
        Self {
            plafond: plafond.clamp(1, LIGNES_MAX),
            generation: 0,
            lignes: BTreeMap::new(),
            evenements: Vec::new(),
            modifies: BTreeSet::new(),
            refus_table_pleine: 0,
            refus_du_pas: 0,
        }
    }

    /// Nombre maximal de lignes.
    pub const fn plafond(&self) -> usize {
        self.plafond
    }

    /// Nombre de lignes : les objets modifiés.
    pub fn len(&self) -> usize {
        self.lignes.len()
    }

    /// Aucun objet modifié.
    pub fn is_empty(&self) -> bool {
        self.lignes.is_empty()
    }

    /// Valeur du compteur de remises : la génération d'une ligne qui naît maintenant.
    pub const fn generation(&self) -> u16 {
        self.generation
    }

    /// La table a atteint son plafond : toute nouvelle rupture est refusée. L'appelant traite alors les objets
    /// `cassable` intacts comme des objets `fixe` (le véhicule s'arrête).
    pub fn est_pleine(&self) -> bool {
        self.lignes.len() >= self.plafond
    }

    /// Nombre de ruptures que la table peut accepter avant la publication suivante : lignes libres, et place
    /// dans les événements en attente. Le module `obstacles` le lit avant le pas des véhicules : il ne laisse
    /// pas céder plus d'objets.
    pub fn ruptures_possibles(&self) -> usize {
        let lignes = self.plafond.saturating_sub(self.lignes.len());
        let evenements = EVENEMENTS_MAX.saturating_sub(self.evenements.len()) / EVENEMENTS_PAR_TRANSITION;
        lignes.min(evenements)
    }

    /// Nombre de ruptures refusées parce que la table est pleine, depuis la création de la table (pour les
    /// mesures). Le compteur sature à `u64::MAX`.
    pub const fn ruptures_refusees(&self) -> u64 {
        self.refus_table_pleine
    }

    /// État de l'objet `id`.
    pub fn etat(&self, id: Id) -> EtatObjet {
        if self.lignes.contains_key(&id) {
            EtatObjet::Casse
        } else {
            EtatObjet::Intact
        }
    }

    /// Ligne de l'objet `id`. `None` : objet intact.
    pub fn ligne(&self, id: Id) -> Option<&Ligne> {
        self.lignes.get(&id)
    }

    /// Lignes, triées par `Id`.
    pub fn lignes(&self) -> impl Iterator<Item = (Id, &Ligne)> {
        self.lignes.iter().map(|(id, ligne)| (*id, ligne))
    }

    /// Version de l'état de l'objet `id`. Objet intact : génération de la table, révision 0. Cette version remplace
    /// toute ligne passée de l'objet, et la ligne suivante la remplace.
    pub fn version(&self, id: Id) -> Version {
        self.lignes.get(&id).map_or(
            Version {
                generation: self.generation,
                revision: 0,
            },
            Ligne::version,
        )
    }

    /// Casse l'objet `id` : transition `Intact → Casse`. Rend la version de la ligne née.
    ///
    /// Écrit `ObjetCasse`, `CollisionChangee`, puis `FonctionCoupee` si le modèle a une lampe. Chaque `MORCEAU_<n>`
    /// de `definition` devient une pièce [`EtatMorceau::Libre`] ; sans morceau, l'objet part entier
    /// ([`PIECE_ENTIERE`]). Table pleine : refus ([`ErreurEtat::TablePleine`]), compté, sans autre changement.
    pub fn casser(
        &mut self,
        id: Id,
        definition: &Definition,
        rupture: &Rupture,
    ) -> Result<Version, ErreurEtat> {
        let Some(seuil_ns) = definition.fiche.seuil_rupture_ns() else {
            return Err(ErreurEtat::PasCassable(definition.classe()));
        };
        let morceaux = || {
            if definition.morceaux.is_empty() {
                BTreeMap::from([(PIECE_ENTIERE, EtatMorceau::Libre)])
            } else {
                definition
                    .morceaux
                    .iter()
                    .map(|m| (m.numero, EtatMorceau::Libre))
                    .collect()
            }
        };
        self.naitre(id, seuil_ns, rupture, morceaux, !definition.lumieres.is_empty())
    }

    /// Ouvre le panneau cassable `id` (vitrine d'un bâtiment, module [`crate::vitrine`]) : transition
    /// `Intact → Casse`. Rend la version de la ligne née. `seuil_ns` : seuil de rupture du panneau (N·s).
    ///
    /// Un panneau est un objet à une seule pièce, [`PIECE_PANNEAU`], retirée du monde dès la rupture : aucun corps
    /// ne naît. Écrit `ObjetCasse` puis `CollisionChangee`. Mêmes refus et mêmes bornes que
    /// [`TableEtats::casser`] ; le panneau revient par [`TableEtats::remettre`].
    pub fn ouvrir_panneau(
        &mut self,
        id: Id,
        seuil_ns: f32,
        rupture: &Rupture,
    ) -> Result<Version, ErreurEtat> {
        if !seuil_ns.is_finite() {
            return Err(ErreurEtat::ValeurRefusee("seuil du panneau"));
        }
        let morceaux = || BTreeMap::from([(PIECE_PANNEAU, EtatMorceau::Retire)]);
        self.naitre(id, seuil_ns, rupture, morceaux, false)
    }

    /// Fait naître la ligne de l'objet `id` : contrôles communs d'une rupture, événements, objet modifié.
    fn naitre(
        &mut self,
        id: Id,
        seuil_ns: f32,
        rupture: &Rupture,
        morceaux: impl FnOnce() -> BTreeMap<u8, EtatMorceau>,
        lumiere: bool,
    ) -> Result<Version, ErreurEtat> {
        rupture.verifier()?;
        if self.lignes.contains_key(&id) {
            return Err(ErreurEtat::DejaCasse);
        }
        if rupture.impulsion_ns < seuil_ns {
            return Err(ErreurEtat::SousLeSeuil {
                impulsion_ns: rupture.impulsion_ns,
                seuil_ns,
            });
        }
        if self.est_pleine() {
            self.refus_table_pleine = self.refus_table_pleine.saturating_add(1);
            self.refus_du_pas = self.refus_du_pas.saturating_add(1);
            return Err(ErreurEtat::TablePleine(self.plafond));
        }
        if self.evenements.len() + EVENEMENTS_PAR_TRANSITION > EVENEMENTS_MAX {
            return Err(ErreurEtat::PublicationPleine);
        }

        let ligne = Ligne {
            generation: self.generation,
            revision: 1,
            tick_rupture: rupture.tick,
            boite_intacte: rupture.boite_avant,
            boite_cassee: rupture.boite_apres,
            lumiere,
            morceaux: morceaux(),
        };
        let version = ligne.version();
        self.evenements.push(Evenement::ObjetCasse {
            id,
            tick: rupture.tick,
            impulsion_ns: rupture.impulsion_ns,
            cause: rupture.cause,
            position: rupture.position,
        });
        self.evenements.push(Evenement::CollisionChangee {
            id,
            boite_avant: Some(rupture.boite_avant),
            boite_apres: rupture.boite_apres,
        });
        if ligne.lumiere {
            self.evenements.push(Evenement::FonctionCoupee {
                id,
                fonction: Fonction::Lumiere,
            });
        }
        self.lignes.insert(id, ligne);
        self.modifies.insert(id);
        Ok(version)
    }

    /// Change l'état de la pièce `numero` de l'objet `id`. `generation` : génération de la ligne connue de
    /// l'appelant ; une autre valeur est refusée (ordre d'une vie passée de l'objet).
    ///
    /// Rend `true` si la ligne a changé : sa révision avance de 1. Le même état deux fois : `false`, rien ne change.
    pub fn changer_morceau(
        &mut self,
        id: Id,
        generation: u16,
        numero: u8,
        etat: EtatMorceau,
    ) -> Result<bool, ErreurEtat> {
        if let EtatMorceau::Endormi(pose) = &etat {
            pose.verifier()?;
        }
        let ligne = self.lignes.get_mut(&id).ok_or(ErreurEtat::ObjetIntact)?;
        if ligne.generation != generation {
            return Err(ErreurEtat::GenerationPerimee {
                recue: generation,
                courante: ligne.generation,
            });
        }
        let actuel = ligne
            .morceaux
            .get_mut(&numero)
            .ok_or(ErreurEtat::MorceauInconnu(numero))?;
        if *actuel == etat {
            return Ok(false);
        }
        if *actuel == EtatMorceau::Retire {
            return Err(ErreurEtat::MorceauRetire(numero));
        }
        *actuel = etat;
        ligne.revision = ligne.revision.wrapping_add(1);
        self.modifies.insert(id);
        Ok(true)
    }

    /// Remet l'objet `id` à l'état de la carte (Q-E8). Rend la génération de la table après la remise.
    ///
    /// `place_libre(id, boite)` : la boîte de l'objet intact est-elle libre ? L'appelant connaît les véhicules, les
    /// personnages et les corps ; les pièces de l'objet `id` ne comptent pas, la remise les retire. Place
    /// occupée : refus, rien ne change.
    ///
    /// Écrit `ObjetRemis`, `CollisionChangee`, puis `FonctionRetablie` si l'objet a une lampe.
    pub fn remettre(
        &mut self,
        id: Id,
        tick: u64,
        place_libre: impl FnOnce(Id, &Obb) -> bool,
    ) -> Result<u16, ErreurEtat> {
        let ligne = self.lignes.get(&id).ok_or(ErreurEtat::ObjetIntact)?;
        if self.evenements.len() + EVENEMENTS_PAR_TRANSITION > EVENEMENTS_MAX {
            return Err(ErreurEtat::PublicationPleine);
        }
        if !place_libre(id, &ligne.boite_intacte) {
            return Err(ErreurEtat::PlaceOccupee);
        }
        self.retirer_ligne(id, tick);
        Ok(self.generation)
    }

    /// Rend les événements et les objets modifiés depuis la publication d'avant, et les oublie. À appeler une fois
    /// par pas fixe, après le pas des véhicules.
    pub fn publier(&mut self) -> Publication {
        Publication {
            evenements: mem::take(&mut self.evenements),
            modifies: mem::take(&mut self.modifies).into_iter().collect(),
            ruptures_refusees: mem::take(&mut self.refus_du_pas),
        }
    }

    /// Supprime la ligne de `id`, avance la génération et écrit les événements de la remise.
    fn retirer_ligne(&mut self, id: Id, tick: u64) {
        let Some(ligne) = self.lignes.remove(&id) else {
            return;
        };
        self.generation = self.generation.wrapping_add(1);
        self.evenements.push(Evenement::ObjetRemis {
            id,
            tick,
            generation: self.generation,
        });
        self.evenements.push(Evenement::CollisionChangee {
            id,
            boite_avant: ligne.boite_cassee,
            boite_apres: Some(ligne.boite_intacte),
        });
        if ligne.lumiere {
            self.evenements.push(Evenement::FonctionRetablie {
                id,
                fonction: Fonction::Lumiere,
            });
        }
        self.modifies.insert(id);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{
        fiche::Fiche,
        fixture::{FICHE_LAMPADAIRE, ModeleFixture, boite, lampadaire},
    };

    const MOBILE: &str = r#"{ "version": 1, "classe": "mobile", "masse_kg": 60, "materiau": "bois",
                              "reapparition_s": 600, "degats_vehicule": 0.01 }"#;
    const FIXE: &str = r#"{ "version": 1, "classe": "fixe", "materiau": "beton" }"#;
    /// Cassable sans morceau ni lampe : l'objet part entier.
    const ENTIER: &str = r#"{ "version": 1, "classe": "cassable", "masse_kg": 80, "seuil_rupture_ns": 2000,
                              "materiau": "metal", "reapparition_s": 600, "degats_vehicule": 0.02 }"#;
    /// Cassable à deux morceaux, sans lampe.
    const DEUX: &str = r#"{ "version": 1, "classe": "cassable", "masse_kg": 80, "seuil_rupture_ns": 2000,
                            "materiau": "beton", "morceaux": ["MORCEAU_1", "MORCEAU_2"], "reapparition_s": 600,
                            "degats_vehicule": 0.02 }"#;

    fn definition(fiche: &str, modele: &ModeleFixture) -> Definition {
        Definition::lire("essai.glb", Fiche::lire(fiche.as_bytes()).unwrap(), &modele.glb()).unwrap()
    }

    fn def_lampadaire() -> Definition {
        definition(FICHE_LAMPADAIRE, &lampadaire())
    }

    /// Objet simple : une racine, un visuel, un `-col`.
    fn caisse() -> ModeleFixture {
        let forme = || Some(boite([0.0, 0.4, 0.0], [0.3, 0.4, 0.3]));
        let mut m = ModeleFixture::default();
        let racine = m.ajouter("caisse", None, [0.0; 3], forme());
        m.ajouter("caisse-col", Some(racine), [0.0; 3], forme());
        m
    }

    /// Borne à deux morceaux. `MORCEAU_2` est écrit avant `MORCEAU_1` dans le fichier.
    fn borne() -> ModeleFixture {
        let mut m = ModeleFixture::default();
        let racine = m.ajouter("borne", None, [0.0; 3], None);
        m.ajouter(
            "borne-col",
            Some(racine),
            [0.0; 3],
            Some(boite([0.0, 0.5, 0.0], [0.2, 0.5, 0.2])),
        );
        for (n, y) in [(2, 0.75), (1, 0.25)] {
            let forme = || Some(boite([0.0, y, 0.0], [0.2, 0.25, 0.2]));
            let piece = m.ajouter(&format!("MORCEAU_{n}"), Some(racine), [0.0; 3], forme());
            m.ajouter(&format!("MORCEAU_{n}-col"), Some(piece), [0.0; 3], forme());
        }
        m
    }

    /// Boîte du monde, à l'abscisse `x`.
    fn boite_monde(x: f64, demi_y: f64) -> Obb {
        Obb {
            centre: [x, demi_y, 0.0],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            demi: [0.2, demi_y, 0.2],
        }
    }

    /// Rupture au tick `tick`, par un choc de `impulsion_ns`.
    fn rupture(tick: u64, impulsion_ns: f32) -> Rupture {
        Rupture {
            tick,
            impulsion_ns,
            cause: Some(Cause(7)),
            position: [0.1, 0.5, 0.0],
            boite_avant: boite_monde(0.0, 4.0),
            boite_apres: Some(boite_monde(0.0, 0.15)),
        }
    }

    fn pose(x: f64) -> PoseMorceau {
        PoseMorceau {
            position: [x, 0.1, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }
    }

    fn libre(_: Id, _: &Obb) -> bool {
        true
    }

    #[test]
    fn objet_au_repos_sans_ligne() {
        let mut table = TableEtats::new();
        assert!(table.is_empty());
        assert_eq!(table.etat(Id(1)), EtatObjet::Intact);
        assert!(table.ligne(Id(1)).is_none());
        assert_eq!(
            table.version(Id(1)),
            Version {
                generation: 0,
                revision: 0
            }
        );
        assert!(table.publier().is_empty());
    }

    #[test]
    fn rupture_cree_la_ligne_et_les_evenements() {
        let def = def_lampadaire();
        let mut table = TableEtats::new();
        let id = Id(42);
        let r = rupture(100, 6_500.0);
        let version = table.casser(id, &def, &r).unwrap();
        assert_eq!(
            version,
            Version {
                generation: 0,
                revision: 1
            }
        );
        assert_eq!(table.etat(id), EtatObjet::Casse);
        assert_eq!(table.len(), 1);
        let ligne = table.ligne(id).unwrap();
        assert_eq!(ligne.tick_rupture, 100);
        assert!(ligne.lumiere);
        assert_eq!(ligne.boite_intacte, r.boite_avant);
        assert_eq!(ligne.boite_cassee, r.boite_apres);
        assert_eq!(
            ligne.morceaux.iter().collect::<Vec<_>>(),
            [(&1, &EtatMorceau::Libre)]
        );
        assert_eq!(table.version(id), version);

        let publication = table.publier();
        assert_eq!(
            publication.evenements,
            [
                Evenement::ObjetCasse {
                    id,
                    tick: 100,
                    impulsion_ns: 6_500.0,
                    cause: Some(Cause(7)),
                    position: r.position,
                },
                Evenement::CollisionChangee {
                    id,
                    boite_avant: Some(r.boite_avant),
                    boite_apres: r.boite_apres,
                },
                Evenement::FonctionCoupee {
                    id,
                    fonction: Fonction::Lumiere,
                },
            ]
        );
        assert_eq!(publication.modifies, [id]);
        // Une seule publication : la suivante est vide, la ligne reste.
        assert!(table.publier().is_empty());
        assert_eq!(table.etat(id), EtatObjet::Casse);
    }

    #[test]
    fn seuil_exact_casse() {
        let mut table = TableEtats::new();
        assert!(
            table
                .casser(Id(1), &def_lampadaire(), &rupture(1, 6_000.0))
                .is_ok()
        );
    }

    #[test]
    fn objet_sans_morceau_part_entier_sans_evenement_de_lampe() {
        let def = definition(ENTIER, &caisse());
        let mut table = TableEtats::new();
        table.casser(Id(3), &def, &rupture(1, 2_000.0)).unwrap();
        let ligne = table.ligne(Id(3)).unwrap();
        assert!(!ligne.lumiere);
        assert_eq!(
            ligne.morceaux.iter().collect::<Vec<_>>(),
            [(&PIECE_ENTIERE, &EtatMorceau::Libre)]
        );
        let publication = table.publier();
        assert_eq!(publication.evenements.len(), 2);
        assert!(
            !publication
                .evenements
                .iter()
                .any(|e| matches!(e, Evenement::FonctionCoupee { .. }))
        );
    }

    #[test]
    fn refus_sans_changement() {
        let lampadaire = def_lampadaire();
        let mut table = TableEtats::new();
        let vide = table.clone();
        let id = Id(9);

        assert_eq!(
            table.casser(id, &lampadaire, &rupture(1, 5_999.0)),
            Err(ErreurEtat::SousLeSeuil {
                impulsion_ns: 5_999.0,
                seuil_ns: 6_000.0
            })
        );
        for impulsion in [f32::NAN, f32::INFINITY] {
            assert_eq!(
                table.casser(id, &lampadaire, &rupture(1, impulsion)),
                Err(ErreurEtat::ValeurRefusee("impulsion du choc"))
            );
        }
        let mut point = rupture(1, 9_000.0);
        point.position[1] = f64::NAN;
        assert_eq!(
            table.casser(id, &lampadaire, &point),
            Err(ErreurEtat::ValeurRefusee("point du choc"))
        );
        let mut forme = rupture(1, 9_000.0);
        forme.boite_apres = Some(Obb {
            demi: [f64::INFINITY, 1.0, 1.0],
            ..boite_monde(0.0, 1.0)
        });
        assert_eq!(
            table.casser(id, &lampadaire, &forme),
            Err(ErreurEtat::ValeurRefusee("boîte de collision"))
        );
        assert_eq!(
            table.casser(id, &definition(MOBILE, &caisse()), &rupture(1, 9_000.0)),
            Err(ErreurEtat::PasCassable(Classe::Mobile))
        );
        assert_eq!(
            table.casser(id, &definition(FIXE, &caisse()), &rupture(1, 9_000.0)),
            Err(ErreurEtat::PasCassable(Classe::Fixe))
        );
        assert_eq!(table, vide);

        // Déjà cassé : le deuxième choc ne change rien.
        table.casser(id, &lampadaire, &rupture(1, 9_000.0)).unwrap();
        let cassee = table.clone();
        assert_eq!(
            table.casser(id, &lampadaire, &rupture(2, 9_000.0)),
            Err(ErreurEtat::DejaCasse)
        );
        assert_eq!(table, cassee);
    }

    #[test]
    fn revision_avance_a_chaque_changement() {
        let mut table = TableEtats::new();
        let id = Id(5);
        table.casser(id, &def_lampadaire(), &rupture(1, 7_000.0)).unwrap();
        table.publier();
        let revision = |t: &TableEtats| t.ligne(id).unwrap().revision;

        // Sommeil : révision 2, objet modifié.
        assert_eq!(
            table.changer_morceau(id, 0, 1, EtatMorceau::Endormi(pose(2.0))),
            Ok(true)
        );
        assert_eq!(revision(&table), 2);
        assert_eq!(
            table.ligne(id).unwrap().morceaux[&1],
            EtatMorceau::Endormi(pose(2.0))
        );
        let publication = table.publier();
        assert!(publication.evenements.is_empty());
        assert_eq!(publication.modifies, [id]);

        // Le même état : rien ne change, rien à publier.
        assert_eq!(
            table.changer_morceau(id, 0, 1, EtatMorceau::Endormi(pose(2.0))),
            Ok(false)
        );
        assert_eq!(revision(&table), 2);
        assert!(table.publier().is_empty());

        // Autre pose, réveil, retrait : + 1 à chaque fois.
        assert_eq!(
            table.changer_morceau(id, 0, 1, EtatMorceau::Endormi(pose(3.0))),
            Ok(true)
        );
        assert_eq!(table.changer_morceau(id, 0, 1, EtatMorceau::Libre), Ok(true));
        assert_eq!(table.changer_morceau(id, 0, 1, EtatMorceau::Retire), Ok(true));
        assert_eq!(revision(&table), 5);

        // Une pièce retirée ne revient pas.
        let avant = table.clone();
        assert_eq!(
            table.changer_morceau(id, 0, 1, EtatMorceau::Libre),
            Err(ErreurEtat::MorceauRetire(1))
        );
        assert_eq!(table.changer_morceau(id, 0, 1, EtatMorceau::Retire), Ok(false));
        assert_eq!(table, avant);
    }

    #[test]
    fn ordre_refuse_sans_changement() {
        let mut table = TableEtats::new();
        let id = Id(5);
        table.casser(id, &def_lampadaire(), &rupture(1, 7_000.0)).unwrap();
        let avant = table.clone();

        assert_eq!(
            table.changer_morceau(Id(6), 0, 1, EtatMorceau::Libre),
            Err(ErreurEtat::ObjetIntact)
        );
        assert_eq!(
            table.changer_morceau(id, 0, 2, EtatMorceau::Retire),
            Err(ErreurEtat::MorceauInconnu(2))
        );
        assert_eq!(
            table.changer_morceau(id, 0, PIECE_ENTIERE, EtatMorceau::Retire),
            Err(ErreurEtat::MorceauInconnu(PIECE_ENTIERE))
        );
        let mut fausse = pose(1.0);
        fausse.position[0] = f64::NAN;
        assert_eq!(
            table.changer_morceau(id, 0, 1, EtatMorceau::Endormi(fausse)),
            Err(ErreurEtat::ValeurRefusee("position de la pièce"))
        );
        for rotation in [[0.0; 4], [0.0, 0.0, 0.0, 1.1], [f32::NAN, 0.0, 0.0, 1.0]] {
            let fausse = PoseMorceau {
                rotation,
                ..pose(1.0)
            };
            assert_eq!(
                table.changer_morceau(id, 0, 1, EtatMorceau::Endormi(fausse)),
                Err(ErreurEtat::ValeurRefusee("rotation de la pièce"))
            );
        }
        assert_eq!(table, avant);
    }

    #[test]
    fn remise_rend_l_etat_de_la_carte() {
        let def = def_lampadaire();
        let mut table = TableEtats::new();
        let id = Id(8);
        let r = rupture(10, 8_000.0);
        table.casser(id, &def, &r).unwrap();
        table.publier();

        // Objet intact : rien à remettre.
        assert_eq!(table.remettre(Id(99), 20, libre), Err(ErreurEtat::ObjetIntact));

        // Place occupée : refus, la ligne reste. La table donne l'objet et la boîte de l'objet intact.
        let avant = table.clone();
        let mut vu = None;
        let occupee = |id: Id, boite: &Obb| {
            vu = Some((id, *boite));
            false
        };
        assert_eq!(table.remettre(id, 20, occupee), Err(ErreurEtat::PlaceOccupee));
        assert_eq!(vu, Some((id, r.boite_avant)));
        assert_eq!(table, avant);
        assert!(table.publier().is_empty());

        // Place libre : ligne supprimée, génération + 1.
        assert_eq!(table.remettre(id, 30, libre), Ok(1));
        assert_eq!(table.etat(id), EtatObjet::Intact);
        assert!(table.is_empty());
        assert_eq!(table.generation(), 1);
        let publication = table.publier();
        assert_eq!(
            publication.evenements,
            [
                Evenement::ObjetRemis {
                    id,
                    tick: 30,
                    generation: 1,
                },
                Evenement::CollisionChangee {
                    id,
                    boite_avant: r.boite_apres,
                    boite_apres: Some(r.boite_avant),
                },
                Evenement::FonctionRetablie {
                    id,
                    fonction: Fonction::Lumiere,
                },
            ]
        );
        assert_eq!(publication.modifies, [id]);
    }

    #[test]
    fn ordre_d_une_ancienne_generation_refuse() {
        let def = def_lampadaire();
        let mut table = TableEtats::new();
        let id = Id(8);
        let premiere = table.casser(id, &def, &rupture(10, 8_000.0)).unwrap();
        let intact = {
            table.remettre(id, 20, libre).unwrap();
            table.version(id)
        };
        let seconde = table.casser(id, &def, &rupture(30, 8_000.0)).unwrap();
        assert_eq!(
            seconde,
            Version {
                generation: 1,
                revision: 1
            }
        );
        // Chaque état remplace le précédent, jamais l'inverse.
        assert!(intact.remplace(premiere) && !premiere.remplace(intact));
        assert!(seconde.remplace(intact) && !intact.remplace(seconde));
        assert!(seconde.remplace(premiere));

        // Le corps d'une pièce de la première vie s'endort en retard : refusé.
        let avant = table.clone();
        assert_eq!(
            table.changer_morceau(id, premiere.generation, 1, EtatMorceau::Endormi(pose(1.0))),
            Err(ErreurEtat::GenerationPerimee {
                recue: 0,
                courante: 1
            })
        );
        assert_eq!(table, avant);
    }

    #[test]
    fn table_pleine_refuse_la_rupture_sans_perdre_de_ligne() {
        let def = def_lampadaire();
        let mut table = TableEtats::avec_plafond(3);
        for (tick, n) in [(5, 30), (5, 10), (7, 20)] {
            assert!(!table.est_pleine());
            table.casser(Id(n), &def, &rupture(tick, 7_000.0)).unwrap();
        }
        assert!(table.est_pleine());
        table.publier();
        let copie = |t: &TableEtats| t.lignes().map(|(id, l)| (id, l.clone())).collect::<Vec<_>>();
        let lignes = copie(&table);

        // Table pleine : la rupture est refusée, l'objet reste intact, aucune ligne ne part.
        for essai in 1..=2 {
            assert_eq!(
                table.casser(Id(40), &def, &rupture(9, 7_000.0)),
                Err(ErreurEtat::TablePleine(3))
            );
            assert_eq!(table.ruptures_refusees(), essai);
        }
        assert_eq!(table.etat(Id(40)), EtatObjet::Intact);
        assert_eq!(table.len(), 3);
        assert_eq!(table.generation(), 0);
        assert_eq!(copie(&table), lignes);

        // Aucun événement, aucun objet modifié. Les refus du pas sont donnés une seule fois.
        let publication = table.publier();
        assert!(publication.is_empty());
        assert_eq!(publication.ruptures_refusees, 2);
        assert_eq!(table.publier().ruptures_refusees, 0);
        assert_eq!(table.ruptures_refusees(), 2);

        // Un choc sous le seuil et un objet déjà cassé ne sont pas des refus de table pleine.
        assert!(matches!(
            table.casser(Id(40), &def, &rupture(9, 100.0)),
            Err(ErreurEtat::SousLeSeuil { .. })
        ));
        assert_eq!(
            table.casser(Id(10), &def, &rupture(9, 7_000.0)),
            Err(ErreurEtat::DejaCasse)
        );
        assert_eq!(table.ruptures_refusees(), 2);

        // Place occupée : la ligne reste, la table reste pleine.
        assert_eq!(
            table.remettre(Id(10), 10, |_, _| false),
            Err(ErreurEtat::PlaceOccupee)
        );
        assert_eq!(
            table.casser(Id(40), &def, &rupture(11, 7_000.0)),
            Err(ErreurEtat::TablePleine(3))
        );
        assert_eq!(copie(&table), lignes);

        // Une ligne part seulement par une remise, place libre. La rupture passe alors.
        assert_eq!(table.remettre(Id(10), 12, libre), Ok(1));
        assert!(!table.est_pleine());
        assert_eq!(
            table.casser(Id(40), &def, &rupture(13, 7_000.0)),
            Ok(Version {
                generation: 1,
                revision: 1
            })
        );
        assert_eq!(
            table.lignes().map(|(id, _)| id).collect::<Vec<_>>(),
            [Id(20), Id(30), Id(40)]
        );
        assert_eq!(table.ruptures_refusees(), 3);
    }

    #[test]
    fn plafond_de_la_table_borne() {
        assert_eq!(TableEtats::new().plafond(), LIGNES_MAX);
        assert_eq!(TableEtats::default().plafond(), LIGNES_MAX);
        assert_eq!(TableEtats::avec_plafond(0).plafond(), 1);
        assert_eq!(TableEtats::avec_plafond(usize::MAX).plafond(), LIGNES_MAX);

        // Plafond de 1 : une seule ligne, les ruptures suivantes sont refusées.
        let def = def_lampadaire();
        let mut table = TableEtats::avec_plafond(1);
        table.casser(Id(1), &def, &rupture(1, 7_000.0)).unwrap();
        for n in 2..=5 {
            assert_eq!(
                table.casser(Id(n), &def, &rupture(n, 7_000.0)),
                Err(ErreurEtat::TablePleine(1))
            );
        }
        assert_eq!(table.len(), 1);
        assert_eq!(table.etat(Id(1)), EtatObjet::Casse);
        assert_eq!(table.ruptures_refusees(), 4);
    }

    #[test]
    fn publication_bornee() {
        let def = def_lampadaire();
        let mut table = TableEtats::new();
        let par_rupture = 3;
        let permises = (EVENEMENTS_MAX / par_rupture) as u64;
        for n in 0..permises {
            table.casser(Id(n), &def, &rupture(1, 7_000.0)).unwrap();
        }
        // Plus de place pour les événements d'une rupture ou d'une remise : refus, rien ne change.
        let avant = table.clone();
        assert_eq!(
            table.casser(Id(permises), &def, &rupture(1, 7_000.0)),
            Err(ErreurEtat::PublicationPleine)
        );
        assert_eq!(
            table.remettre(Id(0), 2, libre),
            Err(ErreurEtat::PublicationPleine)
        );
        assert_eq!(table, avant);

        let publication = table.publier();
        assert!(publication.evenements.len() <= EVENEMENTS_MAX);
        assert_eq!(publication.modifies.len() as u64, permises);
        // Après la publication, la table accepte de nouveau.
        assert!(table.casser(Id(permises), &def, &rupture(2, 7_000.0)).is_ok());
        assert_eq!(table.remettre(Id(0), 2, libre), Ok(1));
    }

    #[test]
    fn ordre_fixe() {
        let def = definition(DEUX, &borne());
        // Pièces triées par numéro, quel que soit l'ordre du fichier.
        let mut table = TableEtats::new();
        table.casser(Id(1), &def, &rupture(1, 3_000.0)).unwrap();
        assert_eq!(
            table
                .ligne(Id(1))
                .unwrap()
                .morceaux
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [1, 2]
        );

        // Lignes et objets modifiés triés par `Id`, quel que soit l'ordre des ruptures.
        let jouer = || {
            let mut table = TableEtats::new();
            for (tick, n) in [(3, 70), (1, 20), (2, 90), (2, 10), (4, 50)] {
                table.casser(Id(n), &def, &rupture(tick, 3_000.0)).unwrap();
            }
            table
                .changer_morceau(Id(90), 0, 2, EtatMorceau::Endormi(pose(4.0)))
                .unwrap();
            table.remettre(Id(10), 5, libre).unwrap();
            table
        };
        let mut table = jouer();
        assert_eq!(
            table.lignes().map(|(id, _)| id).collect::<Vec<_>>(),
            [Id(20), Id(50), Id(70), Id(90)]
        );
        // Le même scénario deux fois : la même table, événements en attente compris.
        assert_eq!(table, jouer());
        let publication = table.publier();
        assert_eq!(publication.modifies, [Id(10), Id(20), Id(50), Id(70), Id(90)]);
        assert_eq!(publication, jouer().publier());
    }

    #[test]
    fn version_plus_recente_gagne() {
        let v = |generation, revision| Version { generation, revision };
        // Doublon : ignoré.
        assert!(!v(0, 1).remplace(v(0, 1)));
        // Révision plus grande, même génération.
        assert!(v(0, 2).remplace(v(0, 1)));
        assert!(!v(0, 1).remplace(v(0, 2)));
        // La génération passe avant la révision.
        assert!(v(1, 1).remplace(v(0, 9)));
        assert!(!v(0, 9).remplace(v(1, 1)));
        // Compteurs qui rebouclent.
        assert!(v(0, 1).remplace(v(u16::MAX, 7)));
        assert!(!v(u16::MAX, 7).remplace(v(0, 1)));
        assert!(v(3, 0).remplace(v(3, u16::MAX)));
        assert!(!v(3, u16::MAX).remplace(v(3, 0)));
        // Écart de la moitié du tour : aucun des deux ne gagne.
        assert!(!v(0x8000, 0).remplace(v(0, 0)));
        assert!(!v(0, 0).remplace(v(0x8000, 0)));
    }

    #[test]
    fn revision_reboucle_sans_perdre_l_ordre() {
        let mut table = TableEtats::new();
        let id = Id(1);
        table.casser(id, &def_lampadaire(), &rupture(1, 7_000.0)).unwrap();
        let mut precedente = table.version(id);
        // 65 536 changements : la révision repasse par 0 puis revient à 1.
        for n in 0..=u16::MAX {
            let etat = if n.is_multiple_of(2) {
                EtatMorceau::Endormi(pose(1.0))
            } else {
                EtatMorceau::Libre
            };
            assert_eq!(table.changer_morceau(id, 0, 1, etat), Ok(true));
            let version = table.version(id);
            assert!(version.remplace(precedente) && !precedente.remplace(version));
            precedente = version;
        }
        assert_eq!(table.ligne(id).unwrap().revision, 1);
    }

    #[test]
    fn codes_des_etats() {
        for etat in [EtatObjet::Intact, EtatObjet::Casse] {
            assert_eq!(EtatObjet::depuis_code(etat.code()), Some(etat));
        }
        assert_eq!(EtatObjet::depuis_code(2), None);
        assert_eq!(EtatObjet::depuis_code(u8::MAX), None);
    }
}

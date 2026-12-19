//! Décor cassable vu par les véhicules (`destruction.md` § 4.2 et § 4.3).
//!
//! [`Obstacles`] connaît la place des objets `cassable` de la carte. [`Obstacles::sol`] rend une enveloppe du
//! [`Sol`] du jeu : elle ajoute la boîte du `-col` de chaque objet intact aux plans du décor, avec le seuil de la
//! fiche comme impulsion maximale. Après le pas des véhicules, [`Obstacles::apres_pas`] lit les chocs et casse les
//! objets qui ont cédé ([`TableEtats::casser`]). Le `-col` sort au même pas fixe : l'état de l'objet vient de la
//! table, il n'existe pas de copie.
//!
//! ```text
//! let sol = obstacles.sol(&decor, &table).avec_corps(&corps); // avant le pas
//! avancer_monde(dt, &mut entrees, &sol);                      // pas des véhicules
//! obstacles.apres_pas(tick, &vehicules, &mut table);          // ruptures
//! corps.apres_pas(&pas, &obstacles, &mut table, &mut place);  // pièces détachées (module `corps`)
//! let publication = publier(&mut table);                      // une publication par pas, journal compris
//! ```
//!
//! Règles :
//! - **Identifiant d'un plan** ([`PlanDecor::id`]) : la valeur de l'[`Id`] de l'objet sur la carte. Le décor
//!   statique du jeu ne doit pas donner de plan pour un objet connu ici (pas de double collider), ni un plan du
//!   même identifiant.
//! - **Une seule boîte par objet** : la boîte du `-col` tant que l'objet est intact ; après la rupture, la boîte
//!   du socle, si elle est plus haute que [`SOCLE_FRANCHI_M`]. Un socle bas n'est pas un obstacle pour la caisse
//!   d'un véhicule : un obstacle est un plan pour la caisse, un socle bas arrêterait le véhicule comme un mur.
//!   La table garde la boîte du socle dans tous les cas (`CollisionChangee`).
//! - **Épisode de choc** (décision de Boss, 2026-12-19) : le seuil se compare à la somme des impulsions d'une
//!   paire (véhicule, objet) sur [`EPISODE_PAS`] pas fixes au plus, pas sur un seul pas. Avant chaque pas,
//!   l'impulsion maximale de l'objet pour ce véhicule vaut « seuil − impulsions déjà reçues ». L'épisode se
//!   réarme à la séparation (caisse à plus de [`MARGE_SEPARATION_M`] de la boîte) et quand ses impulsions sortent
//!   de la fenêtre.
//! - **Table pleine** (décision de Boss) : l'impulsion maximale est infinie **avant** le pas. L'enveloppe compte
//!   les objets à qui elle donne un maximum fini pendant le pas : jamais plus que les ruptures que la table peut
//!   accepter ([`TableEtats::ruptures_possibles`]). Un objet cassable ne cède donc jamais sans ligne dans la
//!   table. Un choc qui dépasse le seuil d'un objet resté fixe est une rupture refusée, comptée par la table.
//! - **Arrêt par famille** : [`ReglagesDestruction::cassables`] à `false`, tous les objets sont fixes.
//! - **Ordre fixe** : `BTreeMap` partout, ruptures triées par objet puis par véhicule.
//!
//! Chocs lus après le pas : les obstacles qui ont cédé (`Vehicule::decor_cede`), les objets cassables touchés sans
//! céder (`Vehicule::decor_touche`, décision de Boss : un mur heurté plus fort au même pas ne cache plus le choc
//! du lampadaire), et le choc le plus fort du pas (`Vehicule::choc`) pour un objet resté fixe pendant ce pas.
//!
//! Limite connue : un véhicule donne 8 chocs au plus dans chaque liste. Un neuvième objet cassable touché sans
//! céder au même pas par le même véhicule manque à son épisode (`Vehicule::decor_touche_ignores`).

use std::{cell::RefCell, collections::BTreeMap, fmt, mem, sync::Arc};

use bevy::math::{Mat3, Quat, Vec3};
use mcf_carte::Id;
use mcf_monde::{Obb, PANNEAUX_PAR_MONDE_MAX};
use mcf_vehicule::{AutreChoc, Boite, Contact, PlanDecor, Sol, Vehicule, plan_boite_contre_boite};
use thiserror::Error;

use crate::{
    corps::Corps,
    definition::Definition,
    etat::{Cause, EtatObjet, Publication, Rupture, TableEtats},
    fiche::Classe,
};

/// Nombre maximal d'objets connus.
pub const OBJETS_MAX: usize = 200_000;
/// Nombre maximal d'épisodes de choc suivis. Au-delà, un nouveau choc n'a pas de mémoire : son seuil se compare
/// à l'impulsion d'un seul pas.
pub const EPISODES_MAX: usize = 1_024;
/// Durée maximale d'un épisode de choc, en pas fixes (0,2 s à 30 pas par seconde) : le pas en cours et les
/// `EPISODE_PAS − 1` pas d'avant.
pub const EPISODE_PAS: usize = 6;
/// Distance entre la caisse et la boîte de l'objet au-delà de laquelle l'épisode se réarme (m).
pub const MARGE_SEPARATION_M: f32 = 0.1;
/// Un socle de cette hauteur au plus (m) n'est pas un obstacle pour la caisse d'un véhicule.
pub const SOCLE_FRANCHI_M: f64 = 0.5;
/// Plus grande coordonnée d'un objet (m).
pub const MONDE_MAX_M: f64 = 1.0e6;
/// Bornes de l'échelle d'un objet posé.
pub const BORNES_ECHELLE: (f64, f64) = (0.1, 10.0);

/// Côté d'une case de la grille de recherche (m).
const CASE_M: f64 = 16.0;
/// Au-delà de ce nombre de colonnes de cases, la recherche lit toutes les cases occupées.
const COLONNES_MAX: i64 = 64;
/// Adhérence d'un objet du décor (1 = béton sec, comme `SolAvecBoites`).
pub(crate) const ADHERENCE: f32 = 1.0;
/// Part du seuil gardée comme impulsion maximale quand l'épisode a déjà reçu tout le seuil : une valeur nulle
/// retire le plan de l'obstacle.
const PART_MIN_MAXIMUM: f32 = 1e-3;
/// Écart toléré entre la norme d'une rotation et 1.
const TOLERANCE_ROTATION: f64 = 1e-3;

/// Arrêt par famille d'objets (`destruction.md` § 4.1). Une famille coupée se comporte comme `fixe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReglagesDestruction {
    /// Objets `cassable`.
    pub cassables: bool,
    /// Objets `mobile` (après le lot 1 : pas encore lu).
    pub mobiles: bool,
    /// Panneaux cassables des bâtiments (vitrines, module [`crate::vitrine`]). Coupé : un panneau intact est un
    /// mur fixe ; un panneau déjà ouvert le reste.
    pub panneaux: bool,
}

impl Default for ReglagesDestruction {
    fn default() -> Self {
        Self {
            cassables: true,
            mobiles: true,
            panneaux: true,
        }
    }
}

/// Place d'un objet sur la carte : le repère du modèle dans le repère du monde.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Position de l'origine du modèle (m).
    pub position: [f64; 3],
    /// Rotation : quaternion unitaire `[x, y, z, w]`.
    pub rotation: [f32; 4],
    /// Échelle uniforme, dans [`BORNES_ECHELLE`].
    pub echelle: f64,
}

impl Placement {
    /// Objet posé en `position`, sans rotation, à l'échelle 1.
    pub const fn a(position: [f64; 3]) -> Self {
        Self {
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            echelle: 1.0,
        }
    }

    /// Vérifie le placement. Rend la rotation, unitaire, en `f64`.
    fn verifier(&self) -> Result<[f64; 4], ErreurObstacle> {
        // Un nombre non fini rend chaque comparaison fausse : il est refusé aussi.
        if !self.position.iter().all(|x| x.abs() <= MONDE_MAX_M) {
            return Err(ErreurObstacle::PlacementRefuse("position"));
        }
        if !(BORNES_ECHELLE.0..=BORNES_ECHELLE.1).contains(&self.echelle) {
            return Err(ErreurObstacle::PlacementRefuse("échelle"));
        }
        let q = self.rotation.map(f64::from);
        let norme2: f64 = q.iter().map(|x| x * x).sum();
        if (norme2 - 1.0).abs() <= 2.0 * TOLERANCE_ROTATION {
            let norme = norme2.sqrt();
            Ok(q.map(|x| x / norme))
        } else {
            Err(ErreurObstacle::PlacementRefuse("rotation"))
        }
    }
}

/// Refus d'un objet par [`Obstacles::ajouter`]. Un refus ne change rien.
#[derive(Debug, Clone, Copy, PartialEq, Error)]
pub enum ErreurObstacle {
    /// L'objet n'est pas de la classe `cassable`.
    #[error("objet de classe « {} » : il n'est pas un obstacle cassable", .0.nom())]
    PasCassable(Classe),
    /// La définition n'a pas de boîte de collision pour l'objet entier.
    #[error("objet sans boîte de collision (-col)")]
    SansBoite,
    /// Une valeur du placement n'est pas un nombre fini, ou elle est hors de ses bornes.
    #[error("placement refusé : {0}")]
    PlacementRefuse(&'static str),
    /// Un objet de cet identifiant est déjà connu.
    #[error("objet déjà connu")]
    DejaConnu,
    /// Le nombre d'objets a atteint [`OBJETS_MAX`].
    #[error("trop d'objets cassables (plafond : {0})")]
    TropDObjets(usize),
}

/// Objet `cassable` posé sur la carte, ou panneau cassable d'un bâtiment.
#[derive(Debug, Clone)]
struct Objet {
    /// Définition de l'objet. `None` : panneau cassable ([`Obstacles::ajouter_panneau`]), sans pièce ni socle.
    definition: Option<Arc<Definition>>,
    /// Seuil de rupture (N·s) : celui de la fiche, ou celui du panneau. Infini : panneau refusé, il ne cède jamais.
    seuil_ns: f32,
    /// Boîte du `-col` de l'objet intact (monde).
    intacte: Obb,
    /// La même boîte, pour les véhicules.
    boite: Boite,
    /// Boîte du socle (monde), s'il en a une : elle reste après la rupture.
    socle: Option<Obb>,
    /// Boîte du socle pour les véhicules : seulement s'il est plus haut que [`SOCLE_FRANCHI_M`].
    socle_vehicules: Option<Boite>,
    /// Case de la grille de recherche.
    case: (i32, i32),
    /// Place de l'objet sur la carte : le module `corps` y fait naître les pièces.
    placement: Placement,
    /// Rotation du placement, unitaire, en `f64`.
    rotation: [f64; 4],
}

/// Épisode de choc d'une paire (véhicule, objet).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Episode {
    /// Impulsions des `EPISODE_PAS − 1` derniers pas fixes (N·s), du plus ancien au plus récent.
    passe: [f32; EPISODE_PAS - 1],
    /// Impulsion du pas en cours (N·s).
    courant: f32,
    /// L'épisode continue après le pas en cours.
    garde: bool,
}

impl Episode {
    fn deja_recu_ns(&self) -> f32 {
        self.passe.iter().sum()
    }
}

/// Rupture à demander à la table après le pas.
#[derive(Debug, Clone, Copy)]
struct Candidat {
    /// L'obstacle a cédé pendant le pas des véhicules (`Vehicule::decor_cede`).
    cede: bool,
    objet: Id,
    vehicule: u64,
    /// Impulsion de l'épisode (N·s).
    total_ns: f32,
    point: Vec3,
    /// Vitesse du véhicule au point du choc, après le pas (m/s).
    vitesse: Vec3,
}

/// Rupture acceptée par la table pendant le dernier pas fixe ([`Obstacles::ruptures`]) : le module `corps` y
/// fait naître les pièces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RuptureDuPas {
    /// Objet cassé.
    pub objet: Id,
    /// Véhicule auteur du choc ([`mcf_vehicule::EntreeVehicule`]).
    pub vehicule: u64,
    /// Point du choc (monde, m).
    pub point: Vec3,
    /// Vitesse du véhicule au point du choc, après le pas des véhicules (m/s).
    pub vitesse: Vec3,
}

/// Objets `cassable` de la carte, vus par les véhicules.
#[derive(Debug, Clone, Default)]
pub struct Obstacles {
    /// Arrêt par famille.
    pub reglages: ReglagesDestruction,
    objets: BTreeMap<Id, Objet>,
    /// Grille de recherche : identifiants des objets de chaque case, triés. Un objet est dans une seule case,
    /// celle du centre de sa boîte.
    cases: BTreeMap<(i32, i32), Vec<Id>>,
    /// Plus grand rayon d'un objet autour du centre de sa boîte (m). Il ne diminue pas.
    rayon_max_m: f64,
    /// Nombre de panneaux cassables dans `objets`. Ils ne comptent pas dans [`OBJETS_MAX`].
    panneaux: usize,
    episodes: BTreeMap<(u64, Id), Episode>,
    episodes_refuses: u64,
    anomalies: u64,
    /// Tampon réutilisé des ruptures d'un pas.
    candidats: Vec<Candidat>,
    /// Ruptures acceptées pendant le dernier pas (tampon réutilisé).
    ruptures: Vec<RuptureDuPas>,
}

impl Obstacles {
    /// Aucun objet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Nombre d'objets connus.
    pub fn len(&self) -> usize {
        self.objets.len()
    }

    /// Aucun objet connu.
    pub fn is_empty(&self) -> bool {
        self.objets.is_empty()
    }

    /// L'objet `id` est-il connu ?
    pub fn contient(&self, id: Id) -> bool {
        self.objets.contains_key(&id)
    }

    /// Boîte du `-col` de l'objet `id` intact, repère du monde.
    pub fn boite_intacte(&self, id: Id) -> Option<&Obb> {
        self.objets.get(&id).map(|o| &o.intacte)
    }

    /// Boîte du socle de l'objet `id`, repère du monde : la collision qui reste après la rupture.
    pub fn boite_socle(&self, id: Id) -> Option<&Obb> {
        self.objets.get(&id).and_then(|o| o.socle.as_ref())
    }

    /// Ruptures acceptées par la table pendant le dernier [`Obstacles::apres_pas`], dans l'ordre des ruptures.
    pub fn ruptures(&self) -> &[RuptureDuPas] {
        &self.ruptures
    }

    /// Définition, placement et rotation (unitaire, `f64`) de l'objet `id`.
    pub(crate) fn objet_place(&self, id: Id) -> Option<(&Arc<Definition>, &Placement, &[f64; 4])> {
        let objet = self.objets.get(&id)?;
        let definition = objet.definition.as_ref()?;
        Some((definition, &objet.placement, &objet.rotation))
    }

    /// L'objet peut-il céder ? Non si sa famille est coupée, ou si son seuil est infini (panneau refusé : mur).
    fn peut_ceder(&self, objet: &Objet) -> bool {
        let famille = if objet.definition.is_some() {
            self.reglages.cassables
        } else {
            self.reglages.panneaux
        };
        famille && objet.seuil_ns.is_finite()
    }

    /// Nombre d'épisodes de choc en cours.
    pub fn episodes(&self) -> usize {
        self.episodes.len()
    }

    /// Chocs sans mémoire parce que [`EPISODES_MAX`] épisodes étaient en cours, depuis la création (pour les
    /// mesures).
    pub const fn episodes_refuses(&self) -> u64 {
        self.episodes_refuses
    }

    /// Obstacles qui ont cédé pendant le pas des véhicules sans que la table accepte la rupture, depuis la
    /// création. La réserve de l'enveloppe l'empêche : une valeur différente de zéro est un défaut du code.
    pub const fn anomalies(&self) -> u64 {
        self.anomalies
    }

    /// Ajoute l'objet `id`, de classe `cassable`, posé en `placement`.
    pub fn ajouter(
        &mut self,
        id: Id,
        definition: Arc<Definition>,
        placement: &Placement,
    ) -> Result<(), ErreurObstacle> {
        let Some(seuil_ns) = definition.fiche.seuil_rupture_ns() else {
            return Err(ErreurObstacle::PasCassable(definition.classe()));
        };
        let Some(col) = definition.boite.as_ref() else {
            return Err(ErreurObstacle::SansBoite);
        };
        let rotation = placement.verifier()?;
        if self.objets.contains_key(&id) {
            return Err(ErreurObstacle::DejaConnu);
        }
        if self.objets.len() - self.panneaux >= OBJETS_MAX {
            return Err(ErreurObstacle::TropDObjets(OBJETS_MAX));
        }
        let intacte = placer(col, placement, &rotation)?;
        let socle = match definition.socle.as_ref().and_then(|s| s.boite.as_ref()) {
            Some(b) => Some(placer(b, placement, &rotation)?),
            None => None,
        };
        let mut rayon_m = rayon(&intacte);
        if let Some(s) = &socle {
            rayon_m = rayon_m.max(distance(&s.centre, &intacte.centre) + rayon(s));
        }
        let case = case_de(intacte.centre[0], intacte.centre[2]);
        let liste = self.cases.entry(case).or_default();
        if let Err(place) = liste.binary_search(&id) {
            liste.insert(place, id);
        }
        self.rayon_max_m = self.rayon_max_m.max(rayon_m);
        self.objets.insert(
            id,
            Objet {
                definition: Some(definition),
                seuil_ns,
                boite: boite_vehicule(&intacte),
                socle_vehicules: socle
                    .as_ref()
                    .filter(|s| hauteur(s) > SOCLE_FRANCHI_M)
                    .map(boite_vehicule),
                intacte,
                socle,
                case,
                placement: *placement,
                rotation,
            },
        );
        Ok(())
    }

    /// Ajoute le panneau cassable `id` (vitrine d'un bâtiment), appelé par [`crate::vitrine::Vitrines`]. Sa boîte
    /// `boite` (repère du monde) est un obstacle tant que le panneau est intact. Il n'a ni socle ni pièce : après
    /// la rupture, plus aucun plan. `seuil_ns` infini : le panneau ne cède jamais (panneau refusé : il reste un
    /// mur).
    pub(crate) fn ajouter_panneau(
        &mut self,
        id: Id,
        boite: &Obb,
        seuil_ns: f32,
    ) -> Result<(), ErreurObstacle> {
        // Un nombre non fini rend chaque comparaison fausse : il est refusé aussi.
        let finie = boite.centre.iter().all(|x| x.abs() <= MONDE_MAX_M)
            && boite.axes.iter().flatten().all(|x| x.is_finite())
            && boite.demi.iter().all(|x| *x > 0.0 && *x <= MONDE_MAX_M);
        if !finie {
            return Err(ErreurObstacle::PlacementRefuse("boîte du panneau"));
        }
        if seuil_ns.is_nan() || seuil_ns <= 0.0 {
            return Err(ErreurObstacle::PlacementRefuse("seuil du panneau"));
        }
        if self.objets.contains_key(&id) {
            return Err(ErreurObstacle::DejaConnu);
        }
        // Les panneaux ont leur plafond : un panneau n'est jamais refusé parce que la carte a beaucoup d'objets.
        if self.panneaux >= PANNEAUX_PAR_MONDE_MAX {
            return Err(ErreurObstacle::TropDObjets(PANNEAUX_PAR_MONDE_MAX));
        }
        self.panneaux += 1;
        let case = case_de(boite.centre[0], boite.centre[2]);
        let liste = self.cases.entry(case).or_default();
        if let Err(place) = liste.binary_search(&id) {
            liste.insert(place, id);
        }
        self.rayon_max_m = self.rayon_max_m.max(rayon(boite));
        self.objets.insert(
            id,
            Objet {
                definition: None,
                seuil_ns,
                boite: boite_vehicule(boite),
                socle_vehicules: None,
                intacte: *boite,
                socle: None,
                case,
                placement: Placement::a(boite.centre),
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
        );
        Ok(())
    }

    /// Retire l'objet `id` (chunk déchargé). Rend `false` si l'objet n'est pas connu. La ligne de l'objet dans la
    /// table ne change pas. Un panneau cassable ne se retire pas (`false`) : ses maillages ne sont plus dans les
    /// murs du monde, son retrait ferait un trou.
    pub fn retirer(&mut self, id: Id) -> bool {
        if self.objets.get(&id).is_none_or(|o| o.definition.is_none()) {
            return false;
        }
        let Some(objet) = self.objets.remove(&id) else {
            return false;
        };
        if let Some(liste) = self.cases.get_mut(&objet.case) {
            liste.retain(|x| *x != id);
            if liste.is_empty() {
                self.cases.remove(&objet.case);
            }
        }
        self.episodes.retain(|(_, o), _| *o != id);
        true
    }

    /// Enveloppe de `sol` pour le pas des véhicules : le décor de `sol`, et les objets cassables dans l'état de
    /// `table`. À créer avant chaque pas fixe. La table ne change pas entre cet appel et
    /// [`Obstacles::apres_pas`].
    pub fn sol<'a>(&'a self, sol: &'a dyn Sol, table: &'a TableEtats) -> SolDestruction<'a> {
        SolDestruction {
            sol,
            obstacles: self,
            table,
            places: table.ruptures_possibles(),
            reserves: RefCell::new(Vec::new()),
            corps: None,
        }
    }

    /// Lit les chocs du pas fixe `tick` et casse les objets qui ont cédé. À appeler une fois par pas fixe, après
    /// le pas des véhicules et avant la publication. `vehicules` : identifiant ([`mcf_vehicule::EntreeVehicule`])
    /// et état de chaque véhicule du pas. Rend le nombre de ruptures.
    ///
    /// Un véhicule absent de `vehicules` perd ses épisodes de choc.
    pub fn apres_pas(&mut self, tick: u64, vehicules: &[(u64, &Vehicule)], table: &mut TableEtats) -> u32 {
        self.ruptures.clear();
        if !self.reglages.cassables && !self.reglages.panneaux {
            self.episodes.clear();
            return 0;
        }
        let mut candidats = mem::take(&mut self.candidats);
        candidats.clear();
        for &(vehicule, v) in vehicules {
            // Chocs du pas : les obstacles qui ont cédé, les objets cassables touchés sans céder, puis le choc le
            // plus fort s'il n'est pas dans ces deux listes (objet resté fixe pendant ce pas : table pleine).
            let cedes = v.decor_cede.iter().map(|c| (c, true));
            let touches = v.decor_touche.iter().map(|c| (c, false));
            let fort = v
                .choc
                .iter()
                .filter(|c| {
                    !v.decor_cede
                        .iter()
                        .chain(&v.decor_touche)
                        .any(|d| d.autre == c.autre)
                })
                .map(|c| (c, false));
            for (choc, cede) in cedes.chain(touches).chain(fort) {
                let AutreChoc::Decor(plan) = choc.autre else {
                    continue;
                };
                let id = Id(plan);
                let Some(objet) = self.objets.get(&id) else {
                    continue;
                };
                // Famille coupée, ou panneau refusé : l'objet est fixe, son choc n'ouvre aucun épisode.
                if !self.peut_ceder(objet) {
                    continue;
                }
                // Objet déjà cassé : le choc est celui de son socle. Impulsion non finie : refusée.
                if table.etat(id) == EtatObjet::Casse
                    || !choc.impulsion_ns.is_finite()
                    || choc.impulsion_ns <= 0.0
                {
                    continue;
                }
                let deja = self
                    .episodes
                    .get(&(vehicule, id))
                    .map_or(0.0, Episode::deja_recu_ns);
                let total_ns = deja + choc.impulsion_ns;
                if cede || total_ns >= objet.seuil_ns {
                    candidats.push(Candidat {
                        cede,
                        objet: id,
                        vehicule,
                        // L'obstacle a cédé : la somme vaut le seuil, à l'arrondi près.
                        total_ns: if cede {
                            total_ns.max(objet.seuil_ns)
                        } else {
                            total_ns
                        },
                        point: choc.point,
                        vitesse: v.vitesse + v.vitesse_angulaire.cross(choc.point - v.centre),
                    });
                } else if let Some(e) = self.episodes.get_mut(&(vehicule, id)) {
                    e.courant = choc.impulsion_ns;
                } else if self.episodes.len() < EPISODES_MAX {
                    self.episodes.insert(
                        (vehicule, id),
                        Episode {
                            passe: [0.0; EPISODE_PAS - 1],
                            courant: choc.impulsion_ns,
                            garde: false,
                        },
                    );
                } else {
                    self.episodes_refuses = self.episodes_refuses.saturating_add(1);
                }
            }
            // La fenêtre avance d'un pas. Séparation ou fenêtre vide : l'épisode se réarme.
            let caisse = gonfler(&v.boite_caisse(), MARGE_SEPARATION_M);
            for ((_, id), e) in self
                .episodes
                .range_mut((vehicule, Id(0))..=(vehicule, Id(u64::MAX)))
            {
                e.passe.rotate_left(1);
                e.passe[EPISODE_PAS - 2] = mem::take(&mut e.courant);
                let proche = self
                    .objets
                    .get(id)
                    .is_some_and(|o| plan_boite_contre_boite(&o.boite, &caisse, ADHERENCE, id.0).is_some());
                e.garde = proche && e.passe.iter().any(|x| *x > 0.0);
            }
        }
        self.episodes.retain(|_, e| mem::take(&mut e.garde));

        // Les obstacles qui ont cédé d'abord : leur place dans la table est réservée.
        candidats.sort_by_key(|c| (!c.cede, c.objet, c.vehicule));
        let mut ruptures = 0;
        for c in &candidats {
            let Some(objet) = self.objets.get(&c.objet) else {
                continue;
            };
            // Deux véhicules cassent le même objet au même pas : le premier compte.
            if table.etat(c.objet) == EtatObjet::Casse {
                continue;
            }
            let rupture = Rupture {
                tick,
                impulsion_ns: c.total_ns,
                cause: Some(Cause(c.vehicule)),
                position: [f64::from(c.point.x), f64::from(c.point.y), f64::from(c.point.z)],
                boite_avant: objet.intacte,
                boite_apres: objet.socle,
            };
            let resultat = match &objet.definition {
                Some(definition) => table.casser(c.objet, definition, &rupture),
                // Panneau : une seule pièce, retirée au même pas. Aucun corps ne naît (`objet_place` rend `None`).
                None => table.ouvrir_panneau(c.objet, objet.seuil_ns, &rupture),
            };
            if resultat.is_ok() {
                ruptures += 1;
                self.ruptures.push(RuptureDuPas {
                    objet: c.objet,
                    vehicule: c.vehicule,
                    point: c.point,
                    vitesse: c.vitesse,
                });
                self.episodes.retain(|(_, o), _| *o != c.objet);
            } else {
                // Refus : l'objet reste intact et solide, l'épisode se réarme (un choc = un refus). La table
                // compte le refus si elle est pleine.
                if c.cede {
                    self.anomalies = self.anomalies.saturating_add(1);
                }
                self.episodes.remove(&(c.vehicule, c.objet));
            }
        }
        candidats.clear();
        self.candidats = candidats;
        ruptures
    }

    /// Impulsions déjà reçues par l'objet `id` du véhicule `vehicule` pendant l'épisode en cours (N·s).
    fn deja_recu_ns(&self, vehicule: u64, id: Id) -> f32 {
        self.episodes
            .get(&(vehicule, id))
            .map_or(0.0, Episode::deja_recu_ns)
    }

    /// Ajoute à `sortie` les plans des objets qui touchent `boite`, dans l'état de `table`.
    pub(crate) fn plans(&self, table: &TableEtats, boite: &Boite, sortie: &mut Vec<PlanDecor>) {
        if self.objets.is_empty() {
            return;
        }
        let portee = f64::from(boite.demi.length()) + self.rayon_max_m;
        let (x, z) = (f64::from(boite.centre.x), f64::from(boite.centre.z));
        cases_proches(&self.cases, x, z, portee, |ids: &[Id]| {
            for id in ids {
                let Some(objet) = self.objets.get(id) else {
                    continue;
                };
                let solide = if table.etat(*id) == EtatObjet::Intact {
                    Some(&objet.boite)
                } else {
                    objet.socle_vehicules.as_ref()
                };
                if let Some(plan) = solide.and_then(|b| plan_boite_contre_boite(b, boite, ADHERENCE, id.0)) {
                    sortie.push(plan);
                }
            }
        });
    }
}

/// Appelle `lire` pour chaque case occupée de `cases` à `portee` m au plus du point `(x, z)`, dans l'ordre des
/// cases. Une valeur non finie : aucune case.
pub(crate) fn cases_proches<T>(
    cases: &BTreeMap<(i32, i32), Vec<T>>,
    x: f64,
    z: f64,
    portee: f64,
    mut lire: impl FnMut(&[T]),
) {
    if !(portee.is_finite() && x.is_finite() && z.is_finite()) {
        return;
    }
    let (x0, z0) = case_de(x - portee, z - portee);
    let (x1, z1) = case_de(x + portee, z + portee);
    if i64::from(x1) - i64::from(x0) >= COLONNES_MAX {
        // Zone très grande : toutes les cases occupées, dans l'ordre.
        for (_, liste) in cases
            .iter()
            .filter(|((cx, cz), _)| (x0..=x1).contains(cx) && (z0..=z1).contains(cz))
        {
            lire(liste);
        }
    } else {
        for cx in x0..=x1 {
            for (_, liste) in cases.range((cx, z0)..=(cx, z1)) {
                lire(liste);
            }
        }
    }
}

/// Enveloppe du [`Sol`] du jeu pour un pas fixe : le décor du jeu et les objets cassables
/// ([`Obstacles::sol`]).
pub struct SolDestruction<'a> {
    sol: &'a dyn Sol,
    obstacles: &'a Obstacles,
    table: &'a TableEtats,
    /// Ruptures que la table peut accepter pendant ce pas.
    places: usize,
    /// Objets à qui ce pas a donné une impulsion maximale finie : `places` au plus.
    reserves: RefCell<Vec<Id>>,
    /// Pièces détachées : une pièce endormie est un obstacle ([`SolDestruction::avec_corps`]).
    corps: Option<&'a Corps>,
}

impl fmt::Debug for SolDestruction<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SolDestruction")
            .field("places", &self.places)
            .field("reserves", &self.reserves)
            .finish_non_exhaustive()
    }
}

impl<'a> SolDestruction<'a> {
    /// Ajoute les pièces détachées de `corps` : une pièce endormie est un obstacle des véhicules, avec une
    /// impulsion maximale bornée par sa masse (`destruction.md` § 4.3, point 6). Le véhicule la pousse et ne
    /// s'arrête pas net ; [`Corps::apres_pas`] la réveille.
    #[must_use]
    pub fn avec_corps(mut self, corps: &'a Corps) -> Self {
        self.corps = Some(corps);
        self
    }

    /// Impulsion maximale de l'obstacle `plan`, pour `vehicule` s'il est connu.
    fn maximum_ns(&self, plan: u64, vehicule: Option<u64>) -> f32 {
        let id = Id(plan);
        let Some(objet) = self.obstacles.objets.get(&id) else {
            if let Some(maximum) = self.corps.and_then(|c| c.maximum_ns(plan, self.table)) {
                return maximum;
            }
            return match vehicule {
                Some(v) => self.sol.impulsion_max_vehicule_ns(plan, v),
                None => self.sol.impulsion_max_ns(plan),
            };
        };
        // Famille coupée ou panneau refusé : objet fixe. Objet cassé : le plan est celui du socle, fixe.
        if !self.obstacles.peut_ceder(objet) || self.table.etat(id) == EtatObjet::Casse {
            return f32::INFINITY;
        }
        // Réserve : un objet de plus que les places de la table reste fixe pendant ce pas.
        let mut reserves = self.reserves.borrow_mut();
        if !reserves.contains(&id) {
            if reserves.len() >= self.places {
                return f32::INFINITY;
            }
            reserves.push(id);
        }
        let deja = vehicule.map_or(0.0, |v| self.obstacles.deja_recu_ns(v, id));
        (objet.seuil_ns - deja).max(objet.seuil_ns * PART_MIN_MAXIMUM)
    }
}

impl Sol for SolDestruction<'_> {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        self.sol.lancer(origine, direction, longueur)
    }

    fn plans_contre_boite(&self, boite: &Boite, sortie: &mut Vec<PlanDecor>) {
        self.sol.plans_contre_boite(boite, sortie);
        self.obstacles.plans(self.table, boite, sortie);
        if let Some(corps) = self.corps {
            corps.plans(self.table, boite, sortie);
        }
    }

    fn impulsion_max_ns(&self, id: u64) -> f32 {
        self.maximum_ns(id, None)
    }

    fn impulsion_max_vehicule_ns(&self, id: u64, vehicule: u64) -> f32 {
        self.maximum_ns(id, Some(vehicule))
    }
}

/// Message du journal pour le pas publié, si la table a refusé des ruptures : un seul message par pas, quel que
/// soit le nombre de refus.
pub fn avertissement(publication: &Publication, table: &TableEtats) -> Option<String> {
    (publication.ruptures_refusees != 0).then(|| {
        format!(
            "destruction : table des objets modifiés pleine ({} lignes sur {}), {} rupture(s) refusée(s) pendant ce \
             pas ({} depuis le début) : les objets cassables intacts se comportent comme des objets fixes",
            table.len(),
            table.plafond(),
            publication.ruptures_refusees,
            table.ruptures_refusees(),
        )
    })
}

/// Publie le pas fixe ([`TableEtats::publier`]) et écrit [`avertissement`] au journal, s'il y en a un.
pub fn publier(table: &mut TableEtats) -> Publication {
    let publication = table.publier();
    if let Some(message) = avertissement(&publication, table) {
        bevy::log::warn!("{message}");
    }
    publication
}

/// Case de la grille de recherche du point `(x, z)`.
pub(crate) fn case_de(x: f64, z: f64) -> (i32, i32) {
    // `as` sature : un point hors du monde va dans la dernière case.
    ((x / CASE_M).floor() as i32, (z / CASE_M).floor() as i32)
}

pub(crate) fn croix(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Tourne `v` par le quaternion unitaire `q` (`[x, y, z, w]`) : `v + 2w (u × v) + 2 u × (u × v)`.
pub(crate) fn tourner(q: &[f64; 4], v: [f64; 3]) -> [f64; 3] {
    let u = [q[0], q[1], q[2]];
    let t = croix(u, v).map(|x| 2.0 * x);
    let s = croix(u, t);
    [
        v[0] + q[3] * t[0] + s[0],
        v[1] + q[3] * t[1] + s[1],
        v[2] + q[3] * t[2] + s[2],
    ]
}

/// Boîte `boite` du repère du modèle, dans le repère du monde.
fn placer(boite: &Obb, placement: &Placement, rotation: &[f64; 4]) -> Result<Obb, ErreurObstacle> {
    let e = placement.echelle;
    let centre = tourner(rotation, boite.centre.map(|x| x * e));
    let monde = Obb {
        centre: [
            placement.position[0] + centre[0],
            placement.position[1] + centre[1],
            placement.position[2] + centre[2],
        ],
        axes: boite.axes.map(|a| tourner(rotation, a)),
        demi: boite.demi.map(|x| x * e),
    };
    let fini = monde
        .centre
        .iter()
        .chain(monde.axes.iter().flatten())
        .chain(&monde.demi)
        .all(|x| x.is_finite());
    if fini {
        Ok(monde)
    } else {
        Err(ErreurObstacle::PlacementRefuse("boîte de collision"))
    }
}

/// Rayon de la sphère qui contient la boîte (m).
pub(crate) fn rayon(boite: &Obb) -> f64 {
    boite.demi.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn distance(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

/// Hauteur de la boîte sur l'axe Y du monde (m).
fn hauteur(boite: &Obb) -> f64 {
    2.0 * boite
        .axes
        .iter()
        .zip(&boite.demi)
        .map(|(a, d)| a[1].abs() * d)
        .sum::<f64>()
}

/// Boîte du monde pour la physique des véhicules (`f32`).
pub(crate) fn boite_vehicule(boite: &Obb) -> Boite {
    let axe = |i: usize| {
        Vec3::new(
            boite.axes[i][0] as f32,
            boite.axes[i][1] as f32,
            boite.axes[i][2] as f32,
        )
    };
    let (x, y, mut z) = (axe(0), axe(1), axe(2));
    // Repère indirect : un axe retourné donne la même boîte et une rotation valide.
    if x.cross(y).dot(z) < 0.0 {
        z = -z;
    }
    Boite {
        centre: Vec3::new(
            boite.centre[0] as f32,
            boite.centre[1] as f32,
            boite.centre[2] as f32,
        ),
        rotation: Quat::from_mat3(&Mat3::from_cols(x, y, z)).normalize(),
        demi: Vec3::new(boite.demi[0] as f32, boite.demi[1] as f32, boite.demi[2] as f32),
    }
}

/// `boite`, plus grande de `marge` de chaque côté.
fn gonfler(boite: &Boite, marge: f32) -> Boite {
    Boite {
        demi: boite.demi + Vec3::splat(marge),
        ..*boite
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use mcf_vehicule::{
        ChocVehicule, Commandes, EtatDynamique, Fiche as FicheVehicule, Preferences, SolAvecBoites,
        fiche::BERLINE,
    };

    use super::*;
    use crate::{
        etat::{Evenement, Fonction},
        fiche::Fiche,
        fixture::{FICHE_LAMPADAIRE, ModeleFixture, boite, lampadaire},
    };

    /// Pas fixe du serveur (30 par seconde).
    const DT: f32 = 1.0 / 30.0;
    const MASSE_KG: f32 = 1_400.0;
    /// Seuil de la fiche du lampadaire d'essai (N·s).
    const SEUIL_NS: f32 = 6_000.0;
    const LAMPE: Id = Id(0x1A3F_0000_0000_0042);
    /// `Vehicule::avancer` donne l'identifiant 0 au véhicule.
    const VOITURE: u64 = 0;
    const FIXE: &str = r#"{ "version": 1, "classe": "fixe", "materiau": "beton" }"#;

    fn definition(fiche: &str, modele: &ModeleFixture) -> Arc<Definition> {
        Arc::new(
            Definition::lire("essai.glb", Fiche::lire(fiche.as_bytes()).unwrap(), &modele.glb()).unwrap(),
        )
    }

    fn def_lampadaire() -> Arc<Definition> {
        definition(FICHE_LAMPADAIRE, &lampadaire())
    }

    /// Lampadaire d'essai avec un autre seuil de rupture.
    fn def_seuil(seuil_ns: f32) -> Arc<Definition> {
        let fiche = FICHE_LAMPADAIRE.replace(
            "\"seuil_rupture_ns\": 6000",
            &format!("\"seuil_rupture_ns\": {seuil_ns}"),
        );
        assert_ne!(fiche, FICHE_LAMPADAIRE);
        definition(&fiche, &lampadaire())
    }

    /// Lampadaire d'essai avec un socle de 1,2 m de haut : un obstacle pour les véhicules.
    fn def_socle_haut() -> Arc<Definition> {
        let mut m = lampadaire();
        let col = m.indice("SOCLE-col").unwrap();
        m.noeuds[col].maillage = Some(boite([0.0, 0.6, 0.0], [0.2, 0.6, 0.2]));
        definition(FICHE_LAMPADAIRE, &m)
    }

    /// Berline de référence ramenée à 1 400 kg, lancée à `vitesse` m/s vers −Z.
    fn vehicule(vitesse: f32) -> Vehicule {
        let mut fiche = FicheVehicule::lire(BERLINE.as_bytes()).unwrap();
        fiche.masse_kg = MASSE_KG;
        let mut v = Vehicule::nouveau(Arc::new(fiche), Vec3::ZERO, Quat::IDENTITY);
        v.vitesse = v.avant() * vitesse;
        v
    }

    /// Avant de la caisse sur l'axe Z (avant = −Z : le plus petit z des coins).
    fn avant_z(v: &Vehicule) -> f32 {
        v.boite_caisse()
            .coins()
            .iter()
            .map(|c| c.z)
            .fold(f32::MAX, f32::min)
    }

    /// Boîte de recherche de 3 m de demi-côté autour du pied d'un objet.
    fn autour(position: [f64; 3]) -> Boite {
        Boite {
            centre: Vec3::new(position[0] as f32, position[1] as f32 + 1.0, position[2] as f32),
            rotation: Quat::IDENTITY,
            demi: Vec3::splat(3.0),
        }
    }

    /// Une berline, un sol plan, des objets cassables, la table du serveur.
    struct Scene {
        obstacles: Obstacles,
        table: TableEtats,
        v: Vehicule,
        decor: SolAvecBoites,
        tick: u64,
        /// Pied du lampadaire [`LAMPE`].
        pied: [f64; 3],
    }

    impl Scene {
        /// Berline à `vitesse` m/s. Le lampadaire [`LAMPE`] est devant elle : la face de son `-col` est à
        /// `ecart` m de l'avant de la caisse.
        fn nouvelle(vitesse: f32, ecart: f32, definition: Arc<Definition>) -> Self {
            let v = vehicule(vitesse);
            let pied = [0.0, 0.0, f64::from(avant_z(&v) - ecart - 0.2)];
            let mut obstacles = Obstacles::new();
            obstacles.ajouter(LAMPE, definition, &Placement::a(pied)).unwrap();
            Self {
                obstacles,
                table: TableEtats::new(),
                v,
                decor: SolAvecBoites::default(),
                tick: 0,
                pied,
            }
        }

        /// Un pas fixe du serveur : véhicules, ruptures, publication. Rend le nombre de ruptures.
        fn pas(&mut self) -> (u32, Publication) {
            let prefs = Preferences::default();
            {
                let sol = self.obstacles.sol(&self.decor, &self.table);
                self.v.avancer(DT, Commandes::default(), &prefs, &sol);
            }
            let ruptures = self
                .obstacles
                .apres_pas(self.tick, &[(VOITURE, &self.v)], &mut self.table);
            self.tick += 1;
            (ruptures, publier(&mut self.table))
        }

        /// Nombre de plans de l'objet `id` contre `boite`.
        fn plans_de(&self, id: Id, boite: &Boite) -> usize {
            let sol = self.obstacles.sol(&self.decor, &self.table);
            let mut plans = Vec::new();
            sol.plans_contre_boite(boite, &mut plans);
            plans.iter().filter(|p| p.id == id.0).count()
        }

        /// Impulsion maximale de l'objet `id` pour le véhicule `vehicule`, avant un pas.
        fn maximum(&self, id: Id, vehicule: u64) -> f32 {
            self.obstacles
                .sol(&self.decor, &self.table)
                .impulsion_max_vehicule_ns(id.0, vehicule)
        }

        /// Face du `-col` du lampadaire tournée vers la voiture (z).
        fn face_z(&self) -> f32 {
            self.pied[2] as f32 + 0.2
        }
    }

    #[test]
    fn la_voiture_ne_s_arrete_pas_et_le_col_sort_au_meme_pas() {
        let v0 = 50.0 / 3.6;
        let mut s = Scene::nouvelle(v0, 1.0, def_lampadaire());
        assert_eq!(s.plans_de(LAMPE, &autour(s.pied)), 1);
        let mut rupture = None;
        // Vitesse avant le premier pas de choc : sans commande, le frein moteur ralentit déjà la voiture.
        let mut avant_choc = None;
        for pas in 0..20u64 {
            let avant = s.v.vitesse.length();
            let (n, publication) = s.pas();
            if s.v.choc.is_some() {
                avant_choc.get_or_insert(avant);
            }
            if n == 0 {
                assert!(publication.is_empty(), "{publication:?}");
                continue;
            }
            assert!(rupture.is_none(), "une seule rupture");
            assert_eq!(n, 1);
            // État, collision et fonction changent au même pas fixe.
            assert_eq!(s.table.etat(LAMPE), EtatObjet::Casse);
            assert_eq!(publication.modifies, vec![LAMPE]);
            match publication.evenements.as_slice() {
                [
                    Evenement::ObjetCasse {
                        id,
                        tick,
                        impulsion_ns,
                        cause,
                        position,
                    },
                    Evenement::CollisionChangee {
                        boite_avant,
                        boite_apres,
                        ..
                    },
                    Evenement::FonctionCoupee {
                        fonction: Fonction::Lumiere,
                        ..
                    },
                ] => {
                    assert_eq!((*id, *tick), (LAMPE, pas));
                    assert!(*impulsion_ns >= SEUIL_NS, "{impulsion_ns}");
                    assert_eq!(*cause, Some(Cause(VOITURE)));
                    assert!((position[2] - f64::from(s.face_z())).abs() < 0.5, "{position:?}");
                    assert_eq!(boite_avant.as_ref(), s.obstacles.boite_intacte(LAMPE));
                    assert_eq!(boite_apres.as_ref(), s.obstacles.boite_socle(LAMPE));
                    assert!(boite_apres.is_some());
                    println!(
                        "lampadaire {SEUIL_NS} N·s, {MASSE_KG} kg à {:.2} km/h : rupture au pas {pas}, impulsion de \
                         l'épisode {impulsion_ns:.1} N·s, vitesse {avant:.3} → {:.3} m/s ({:.2} km/h), perte depuis \
                         le départ {:.3} m/s (seuil / masse = {:.3})",
                        v0 * 3.6,
                        s.v.vitesse.length(),
                        s.v.vitesse.length() * 3.6,
                        v0 - s.v.vitesse.length(),
                        SEUIL_NS / MASSE_KG,
                    );
                }
                autres => panic!("événements de la rupture : {autres:?}"),
            }
            // Le `-col` est sorti au même pas : plus aucun plan de l'objet (son socle, bas, est franchi).
            assert_eq!(s.plans_de(LAMPE, &autour(s.pied)), 0);
            rupture = Some(s.v.vitesse.length());
        }
        let apres = rupture.expect("le lampadaire doit céder");
        let avant_choc = avant_choc.expect("un choc");
        println!(
            "lampadaire : vitesse avant le premier pas de choc {avant_choc:.3} m/s, après la rupture {apres:.3} m/s, \
             perte de l'épisode {:.3} m/s",
            avant_choc - apres
        );
        // La voiture ne s'arrête pas net : sur tout l'épisode de choc, elle perd « seuil / masse » environ.
        assert!(
            avant_choc - apres <= 1.1 * SEUIL_NS / MASSE_KG + 0.1,
            "{avant_choc} → {apres}"
        );
        assert!(apres > 0.5 * v0, "{apres}");
        assert!(s.v.vitesse.length() > 0.5 * v0, "{:?}", s.v.vitesse);
        assert!(
            s.v.centre.z < s.face_z() - 1.0,
            "la voiture a passé le lampadaire : {:?}",
            s.v.centre
        );
        assert_eq!((s.v.incidents, s.v.plans_ignores), (0, 0));
        assert_eq!(s.obstacles.anomalies(), 0);
        assert_eq!(s.obstacles.episodes(), 0);
        assert_eq!(s.table.len(), 1);
    }

    #[test]
    fn pas_de_double_collider() {
        // Intact : une seule boîte par objet (le `-col`, pas le socle). Le décor du jeu garde ses plans.
        let mut s = Scene::nouvelle(0.0, 1.0, def_socle_haut());
        s.decor.boites.push(autour(s.pied));
        let plans = |s: &Scene| {
            let sol = s.obstacles.sol(&s.decor, &s.table);
            let mut plans = Vec::new();
            sol.plans_contre_boite(&autour(s.pied), &mut plans);
            plans
        };
        let intact = plans(&s);
        assert_eq!(intact.len(), 2, "{intact:?}");
        assert_eq!(intact.iter().filter(|p| p.id == LAMPE.0).count(), 1);
        assert_eq!(s.maximum(LAMPE, VOITURE), SEUIL_NS);

        // Cassé : le `-col` est sorti, le socle haut reste, fixe. Toujours une seule boîte.
        let rupture = Rupture {
            tick: 3,
            impulsion_ns: SEUIL_NS,
            cause: None,
            position: s.pied,
            boite_avant: *s.obstacles.boite_intacte(LAMPE).unwrap(),
            boite_apres: s.obstacles.boite_socle(LAMPE).copied(),
        };
        s.table.casser(LAMPE, &def_socle_haut(), &rupture).unwrap();
        let casse = plans(&s);
        assert_eq!(casse.len(), 2, "{casse:?}");
        let socle = casse.iter().find(|p| p.id == LAMPE.0).unwrap();
        // Le socle fait 1,2 m de haut : son plan n'est pas celui du mât de 8 m.
        assert_ne!(Some(socle), intact.iter().find(|p| p.id == LAMPE.0));
        assert_eq!(s.maximum(LAMPE, VOITURE), f32::INFINITY);

        // Remis : la table est la seule source de l'état, le `-col` revient.
        s.table.remettre(LAMPE, 9, |_, _| true).unwrap();
        assert_eq!(plans(&s), intact);
        assert_eq!(s.maximum(LAMPE, VOITURE), SEUIL_NS);

        // Lampadaire d'essai : son socle de 30 cm est franchi, aucun plan après la rupture.
        let mut bas = Scene::nouvelle(0.0, 1.0, def_lampadaire());
        assert_eq!(bas.plans_de(LAMPE, &autour(bas.pied)), 1);
        bas.table.casser(LAMPE, &def_lampadaire(), &rupture).unwrap();
        assert_eq!(bas.plans_de(LAMPE, &autour(bas.pied)), 0);
    }

    #[test]
    fn table_pleine_la_voiture_s_arrete() {
        let v0 = 50.0 / 3.6;
        let mut s = Scene::nouvelle(v0, 1.0, def_lampadaire());
        // Un autre objet occupe la seule ligne de la table.
        s.table = TableEtats::avec_plafond(1);
        let ailleurs = Obb {
            centre: [500.0, 4.0, 0.0],
            ..*s.obstacles.boite_intacte(LAMPE).unwrap()
        };
        let rupture = Rupture {
            tick: 0,
            impulsion_ns: SEUIL_NS,
            cause: None,
            position: [500.0, 0.5, 0.0],
            boite_avant: ailleurs,
            boite_apres: None,
        };
        s.table.casser(Id(7), &def_lampadaire(), &rupture).unwrap();
        let _ = s.table.publier();
        assert!(s.table.est_pleine());
        assert_eq!(s.table.ruptures_possibles(), 0);
        // Le maximum est infini avant le pas.
        assert_eq!(s.maximum(LAMPE, VOITURE), f32::INFINITY);
        assert!(avertissement(&Publication::default(), &s.table).is_none());

        let face = s.face_z();
        let (mut refus, mut messages, mut enfoncement) = (0, 0, f32::MIN);
        for _ in 0..60 {
            let (n, publication) = s.pas();
            assert_eq!(n, 0);
            assert!(publication.is_empty(), "{publication:?}");
            refus += publication.ruptures_refusees;
            if let Some(message) = avertissement(&publication, &s.table) {
                messages += 1;
                println!("{message}");
            }
            enfoncement = enfoncement.max(face - avant_z(&s.v));
        }
        println!(
            "table pleine : {refus} rupture(s) refusée(s), {messages} message(s), enfoncement {enfoncement:.3} m"
        );
        // L'objet est resté fixe : la voiture s'arrête contre lui.
        assert_eq!(s.table.etat(LAMPE), EtatObjet::Intact);
        assert!(s.v.vitesse.length() < 0.5, "{:?}", s.v.vitesse);
        assert!(enfoncement <= 0.05, "{enfoncement}");
        // Le choc est compté comme une rupture refusée, avec un message par pas.
        assert!((1..=3).contains(&refus), "{refus}");
        assert_eq!(messages, refus);
        assert_eq!(s.table.ruptures_refusees(), u64::from(refus));
        assert_eq!(s.obstacles.anomalies(), 0);
        assert_eq!(s.table.len(), 1);
    }

    /// Impulsions du lampadaire par pas fixe, quand il est fixe (famille coupée), du premier pas de contact au
    /// dernier pas d'une suite de contacts.
    fn impulsions_fixe(v0: f32, ecart: f32) -> Vec<f32> {
        let mut s = Scene::nouvelle(v0, ecart, def_lampadaire());
        s.obstacles.reglages.cassables = false;
        let mut sortie = Vec::new();
        for _ in 0..20 {
            let (n, _) = s.pas();
            assert_eq!(n, 0);
            match s.v.choc {
                Some(c) if c.autre == AutreChoc::Decor(LAMPE.0) => sortie.push(c.impulsion_ns),
                _ if sortie.is_empty() => {}
                _ => break,
            }
        }
        sortie
    }

    #[test]
    fn choc_a_cheval_sur_deux_pas_rupture() {
        // Recherche d'un écart de départ pour lequel le choc contre un lampadaire fixe est partagé entre deux pas
        // fixes (contact anticipé au dernier sous-pas du premier).
        let v0 = 50.0 / 3.6;
        let mut meilleur: Option<(f32, f32, f32)> = None;
        for i in 0..=80 {
            let ecart = 0.8 + 0.01 * i as f32;
            let impulsions = impulsions_fixe(v0, ecart);
            let &[a, b, ..] = impulsions.as_slice() else {
                continue;
            };
            let part = a.min(b) / (a + b);
            if meilleur.is_none_or(|(_, x, y)| part > x.min(y) / (x + y)) {
                meilleur = Some((ecart, a, b));
            }
        }
        let (ecart, a, b) = meilleur.expect("aucun choc sur deux pas fixes entre 0,80 m et 1,60 m");
        // Seuil au-dessus de l'impulsion de chaque pas, sous leur somme.
        let seuil = (a.max(b) + 0.5 * a.min(b)).round();
        println!(
            "choc à cheval : écart {ecart:.2} m, impulsions {a:.1} puis {b:.1} N·s, somme {:.1} N·s, seuil {seuil} N·s",
            a + b
        );
        assert!(a.min(b) >= 0.1 * (a + b), "choc mal partagé : {a} puis {b}");
        assert!(a < seuil && b < seuil && a + b >= seuil);

        let mut s = Scene::nouvelle(v0, ecart, def_seuil(seuil));
        let mut chocs = 0;
        let mut casse = None;
        for _ in 0..20 {
            let (n, publication) = s.pas();
            if s.v.choc.is_some() {
                chocs += 1;
            }
            if n == 0 {
                continue;
            }
            let Some(Evenement::ObjetCasse { impulsion_ns, .. }) = publication.evenements.first() else {
                panic!("{publication:?}");
            };
            assert!(casse.is_none());
            casse = Some((chocs, *impulsion_ns));
        }
        let (pas_du_choc, impulsion_ns) = casse.expect("la somme des deux pas dépasse le seuil : rupture");
        println!(
            "choc à cheval : rupture au pas de choc n° {pas_du_choc}, impulsion de l'épisode {impulsion_ns:.1} N·s"
        );
        // Le premier pas seul ne casse pas ; le second casse, avec la somme de l'épisode.
        assert_eq!(pas_du_choc, 2);
        assert!(impulsion_ns >= seuil, "{impulsion_ns}");
        assert!(
            s.v.vitesse.dot(s.v.avant()) > 0.2,
            "la voiture continue : {:?}",
            s.v.vitesse
        );
        assert_eq!(s.obstacles.anomalies(), 0);
    }

    /// Mur fixe le long de la voiture, à sa droite : sa face est à `ecart` m du côté de la caisse.
    fn mur_a_droite(v: &Vehicule, ecart: f32) -> Boite {
        let droite = v
            .boite_caisse()
            .coins()
            .iter()
            .map(|c| c.x)
            .fold(f32::MIN, f32::max);
        Boite {
            centre: Vec3::new(droite + ecart + 0.25, 1.5, 0.0),
            rotation: Quat::IDENTITY,
            demi: Vec3::new(0.25, 1.5, 20.0),
        }
    }

    /// Berline qui avance à 50 km/h vers le lampadaire et glisse à `glisse` m/s vers un mur fixe, à sa droite. Le
    /// mur (plan 0 du décor) et le lampadaire sont atteints au même moment.
    fn scene_mur(ecart: f32, glisse: f32, definition: Arc<Definition>) -> Scene {
        let v0 = 50.0 / 3.6;
        let mut s = Scene::nouvelle(v0, ecart, definition.clone());
        let ecart_mur = ecart * glisse / v0;
        s.decor.boites.push(mur_a_droite(&s.v, ecart_mur));
        s.v.vitesse += Vec3::X * glisse;
        // Le lampadaire reste devant la caisse pendant toute la glissade.
        let pied = [f64::from(0.5 * ecart_mur), 0.0, s.pied[2]];
        s.obstacles = Obstacles::new();
        s.obstacles
            .ajouter(LAMPE, definition, &Placement::a(pied))
            .unwrap();
        s.pied = pied;
        s
    }

    /// Choc du lampadaire [`LAMPE`] resté en place pendant le dernier pas (`Vehicule::decor_touche`).
    fn touche(v: &Vehicule) -> Option<f32> {
        v.decor_touche
            .iter()
            .find(|c| c.autre == AutreChoc::Decor(LAMPE.0))
            .map(|c| c.impulsion_ns)
    }

    #[test]
    fn mur_et_lampadaire_au_meme_pas_rupture() {
        // Décision B de Boss. La voiture heurte un mur fixe et le lampadaire au même pas : `Vehicule::choc` garde
        // le choc du mur, plus fort. Le choc du lampadaire, partagé entre deux pas fixes, compte quand même dans
        // l'épisode : un seuil juste au-dessus de l'impulsion de chaque pas, sous leur somme, donne une rupture.
        const MUR: AutreChoc = AutreChoc::Decor(0);
        // Mesure : lampadaire au seuil le plus haut d'une fiche, il ne cède pas. Impulsions du lampadaire au
        // premier pas de choc (`a`, le mur est alors le choc le plus fort) et au pas suivant (`b`).
        let mut meilleur: Option<(f32, f32, f32, f32)> = None;
        for glisse in [8.0, 12.0, 5.0] {
            for i in 0..=80 {
                let ecart = 0.8 + 0.01 * i as f32;
                let mut s = scene_mur(ecart, glisse, def_seuil(200_000.0));
                let mut a = None;
                for _ in 0..20 {
                    let (n, _) = s.pas();
                    assert_eq!(n, 0);
                    assert!(s.v.decor_cede.is_empty());
                    if let Some(impulsion) = touche(&s.v) {
                        // Le mur doit cacher le premier choc du lampadaire.
                        a = (s.v.choc.map(|c| c.autre) == Some(MUR)).then_some(impulsion);
                        break;
                    }
                }
                let Some(a) = a else {
                    continue;
                };
                let (n, _) = s.pas();
                assert_eq!(n, 0);
                let Some(b) = touche(&s.v) else {
                    continue;
                };
                let part = a.min(b) / (a + b);
                if meilleur.is_none_or(|(_, _, x, y)| part > x.min(y) / (x + y)) {
                    meilleur = Some((glisse, ecart, a, b));
                }
            }
        }
        let (glisse, ecart, a, b) = meilleur
            .expect("aucun choc du lampadaire sur deux pas, caché par le mur, entre 0,80 m et 1,60 m");
        let seuil = (a.max(b) + 0.5 * a.min(b)).round();
        println!(
            "mur et lampadaire : glissade {glisse} m/s, écart {ecart:.2} m, impulsions du lampadaire {a:.1} puis \
             {b:.1} N·s, somme {:.1} N·s, seuil {seuil} N·s",
            a + b
        );
        assert!(a.min(b) >= 0.05 * (a + b), "choc mal partagé : {a} puis {b}");
        assert!(a < seuil && b < seuil && a + b >= seuil);

        let mut s = scene_mur(ecart, glisse, def_seuil(seuil));
        let mut pas_de_choc = 0;
        let mut casse = None;
        for _ in 0..20 {
            let maximum = s.maximum(LAMPE, VOITURE);
            let (n, publication) = s.pas();
            let lampadaire = touche(&s.v).is_some() || !s.v.decor_cede.is_empty();
            if lampadaire {
                pas_de_choc += 1;
            }
            if pas_de_choc == 1 && lampadaire {
                // Premier pas de choc : le mur est le choc le plus fort, le lampadaire tient, son impulsion est
                // la même que pendant la mesure (même calcul : son maximum n'est pas atteint).
                assert_eq!(n, 0);
                assert_eq!(maximum, seuil);
                assert_eq!(s.v.choc.map(|c| c.autre), Some(MUR), "{:?}", s.v.choc);
                assert_eq!(touche(&s.v), Some(a));
                // L'épisode garde ce choc : le maximum du pas suivant baisse.
                assert_eq!(s.maximum(LAMPE, VOITURE), seuil - a);
            }
            if n == 0 {
                continue;
            }
            let Some(Evenement::ObjetCasse { impulsion_ns, .. }) = publication.evenements.first() else {
                panic!("{publication:?}");
            };
            assert!(casse.is_none());
            casse = Some((pas_de_choc, *impulsion_ns));
        }
        let (pas_du_choc, impulsion_ns) = casse.expect("la somme des deux pas dépasse le seuil : rupture");
        println!(
            "mur et lampadaire : rupture au pas de choc n° {pas_du_choc}, impulsion de l'épisode {impulsion_ns:.1} N·s"
        );
        assert_eq!(pas_du_choc, 2);
        assert!(impulsion_ns >= seuil, "{impulsion_ns}");
        assert_eq!(s.table.etat(LAMPE), EtatObjet::Casse);
        assert_eq!(s.obstacles.anomalies(), 0);
        assert_eq!(s.v.incidents, 0);
    }

    #[test]
    fn choc_touche_sans_ceder_compte_une_fois_dans_l_episode() {
        // Voiture à l'arrêt, à 5 cm du lampadaire. Les chocs sont écrits à la main.
        let mut s = Scene::nouvelle(0.0, 0.05, def_lampadaire());
        let point = Vec3::new(0.0, 0.5, s.face_z());
        let choc = |impulsion_ns: f32, autre: AutreChoc| ChocVehicule {
            point,
            normale: Vec3::Z,
            impulsion_ns,
            autre,
        };
        let mur = choc(20_000.0, AutreChoc::Decor(7));
        let lampe = |impulsion_ns: f32| choc(impulsion_ns, AutreChoc::Decor(LAMPE.0));
        let pas =
            |s: &mut Scene, fort: ChocVehicule, touches: &[ChocVehicule], cedes: &[ChocVehicule]| -> u32 {
                s.v.choc = Some(fort);
                s.v.decor_touche.clear();
                s.v.decor_touche.extend_from_slice(touches);
                s.v.decor_cede.clear();
                s.v.decor_cede.extend_from_slice(cedes);
                s.tick += 1;
                s.obstacles.apres_pas(s.tick, &[(VOITURE, &s.v)], &mut s.table)
            };
        // Le mur est le choc le plus fort : le choc du lampadaire resté en place compte dans l'épisode.
        assert_eq!(pas(&mut s, mur, &[lampe(2_500.0)], &[]), 0);
        assert_eq!(s.maximum(LAMPE, VOITURE), 3_500.0);
        // Le lampadaire est le choc le plus fort et il est aussi dans la liste : il compte une seule fois.
        assert_eq!(pas(&mut s, lampe(1_000.0), &[lampe(1_000.0)], &[]), 0);
        assert_eq!(s.maximum(LAMPE, VOITURE), 2_500.0);
        assert_eq!(s.obstacles.episodes(), 1);
        // Un choc d'un objet inconnu, ou d'impulsion non finie, ne compte pas.
        let inconnu = choc(9_000.0, AutreChoc::Decor(8));
        assert_eq!(pas(&mut s, mur, &[inconnu, lampe(f32::NAN)], &[]), 0);
        assert_eq!(s.maximum(LAMPE, VOITURE), 2_500.0);
        // Le lampadaire cède sous ce qui reste du seuil, le mur est toujours le choc le plus fort : rupture, avec
        // la somme de l'épisode.
        assert_eq!(pas(&mut s, mur, &[], &[lampe(2_500.0)]), 1);
        assert_eq!(s.table.etat(LAMPE), EtatObjet::Casse);
        let publication = s.table.publier();
        assert!(
            matches!(
                publication.evenements.first(),
                Some(Evenement::ObjetCasse { impulsion_ns, .. }) if *impulsion_ns == 6_000.0
            ),
            "{publication:?}"
        );
        assert_eq!(s.obstacles.anomalies(), 0);
    }

    #[test]
    fn episode_par_paire_fenetre_et_separation() {
        // Voiture à l'arrêt, à 5 cm du lampadaire. Les chocs sont écrits à la main.
        let mut s = Scene::nouvelle(0.0, 0.05, def_lampadaire());
        let point = Vec3::new(0.0, 0.5, s.face_z());
        let choc = |impulsion_ns: f32| {
            Some(ChocVehicule {
                point,
                normale: Vec3::Z,
                impulsion_ns,
                autre: AutreChoc::Decor(LAMPE.0),
            })
        };
        let pas = |s: &mut Scene, c: Option<ChocVehicule>| -> u32 {
            s.v.choc = c;
            s.tick += 1;
            s.obstacles.apres_pas(s.tick, &[(VOITURE, &s.v)], &mut s.table)
        };
        assert_eq!(s.maximum(LAMPE, VOITURE), SEUIL_NS);

        // Un choc sous le seuil : le maximum du pas suivant baisse, pour ce véhicule seulement.
        assert_eq!(pas(&mut s, choc(2_500.0)), 0);
        assert_eq!(s.maximum(LAMPE, VOITURE), 3_500.0);
        assert_eq!(s.maximum(LAMPE, 9), SEUIL_NS);
        assert_eq!(
            s.obstacles.sol(&s.decor, &s.table).impulsion_max_ns(LAMPE.0),
            SEUIL_NS
        );
        // Un second choc dans la fenêtre : les impulsions s'ajoutent.
        assert_eq!(pas(&mut s, choc(1_000.0)), 0);
        assert_eq!(s.maximum(LAMPE, VOITURE), 2_500.0);
        // La fenêtre avance : le premier choc compte pour les `EPISODE_PAS − 1` pas qui le suivent.
        for _ in 0..EPISODE_PAS - 3 {
            assert_eq!(pas(&mut s, None), 0);
            assert_eq!(s.maximum(LAMPE, VOITURE), 2_500.0);
        }
        assert_eq!(pas(&mut s, None), 0);
        assert_eq!(s.maximum(LAMPE, VOITURE), 5_000.0);
        assert_eq!(s.obstacles.episodes(), 1);
        assert_eq!(pas(&mut s, None), 0);
        assert_eq!(s.maximum(LAMPE, VOITURE), SEUIL_NS);
        assert_eq!(s.obstacles.episodes(), 0);

        // Séparation : l'épisode se réarme tout de suite.
        assert_eq!(pas(&mut s, choc(2_500.0)), 0);
        assert_eq!(s.maximum(LAMPE, VOITURE), 3_500.0);
        s.v.centre.z += 5.0;
        assert_eq!(pas(&mut s, None), 0);
        assert_eq!(s.maximum(LAMPE, VOITURE), SEUIL_NS);
        s.v.centre.z -= 5.0;

        // Véhicule absent de la liste : ses épisodes partent.
        assert_eq!(pas(&mut s, choc(2_500.0)), 0);
        assert_eq!(s.obstacles.episodes(), 1);
        assert_eq!(s.obstacles.apres_pas(99, &[], &mut s.table), 0);
        assert_eq!(s.obstacles.episodes(), 0);

        // Deux chocs sous le seuil, somme au-dessus : rupture, avec la somme.
        assert_eq!(pas(&mut s, choc(2_500.0)), 0);
        assert_eq!(pas(&mut s, choc(4_000.0)), 1);
        assert_eq!(s.table.etat(LAMPE), EtatObjet::Casse);
        assert_eq!(s.obstacles.episodes(), 0);
        let publication = s.table.publier();
        assert!(
            matches!(
                publication.evenements.first(),
                Some(Evenement::ObjetCasse { impulsion_ns, .. }) if *impulsion_ns == 6_500.0
            ),
            "{publication:?}"
        );
        // Objet cassé : un choc de son socle ne compte plus.
        assert_eq!(pas(&mut s, choc(9_000.0)), 0);
        assert_eq!(s.obstacles.episodes(), 0);
    }

    #[test]
    fn une_place_deux_lampadaires_un_seul_cede() {
        // Deux lampadaires côte à côte devant la voiture, une seule place dans la table : le premier (plus petit
        // identifiant) a la place, l'autre reste fixe pendant le pas. Aucun obstacle ne cède sans ligne.
        let (gauche, droite) = (Id(10), Id(20));
        let mut s = Scene::nouvelle(50.0 / 3.6, 1.0, def_lampadaire());
        let z = s.pied[2];
        s.obstacles = Obstacles::new();
        for (id, x) in [(gauche, -0.5), (droite, 0.5)] {
            s.obstacles
                .ajouter(id, def_lampadaire(), &Placement::a([x, 0.0, z]))
                .unwrap();
        }
        s.table = TableEtats::avec_plafond(1);
        let mut ruptures = 0;
        let mut refus = 0;
        for _ in 0..60 {
            let (n, publication) = s.pas();
            ruptures += n;
            refus += publication.ruptures_refusees;
        }
        println!("une place, deux lampadaires : {ruptures} rupture(s), {refus} refus");
        assert_eq!(ruptures, 1);
        assert_eq!(s.table.etat(gauche), EtatObjet::Casse);
        assert_eq!(s.table.etat(droite), EtatObjet::Intact);
        assert_eq!(s.obstacles.anomalies(), 0);
        assert_eq!(s.v.incidents, 0);
    }

    #[test]
    fn famille_coupee_objet_fixe() {
        let mut s = Scene::nouvelle(50.0 / 3.6, 1.0, def_lampadaire());
        s.obstacles.reglages.cassables = false;
        assert_eq!(s.maximum(LAMPE, VOITURE), f32::INFINITY);
        for _ in 0..60 {
            let (n, publication) = s.pas();
            assert_eq!(n, 0);
            assert!(publication.is_empty());
            assert_eq!(publication.ruptures_refusees, 0);
        }
        assert_eq!(s.table.etat(LAMPE), EtatObjet::Intact);
        assert!(s.v.vitesse.length() < 0.5, "{:?}", s.v.vitesse);
        assert_eq!(s.plans_de(LAMPE, &autour(s.pied)), 1);
    }

    #[test]
    fn rupture_deux_fois_bit_a_bit() {
        let essai = || -> (EtatDynamique, Vec<Publication>) {
            let mut s = Scene::nouvelle(50.0 / 3.6, 1.0, def_lampadaire());
            let publications = (0..30).map(|_| s.pas().1).collect();
            (s.v.etat_dynamique(), publications)
        };
        let a = essai();
        assert!(a.1.iter().any(|p| !p.is_empty()), "le lampadaire doit céder");
        assert_eq!(a, essai());
    }

    #[test]
    fn ajouter_valide_la_fiche_et_le_placement() {
        let mut o = Obstacles::new();
        let ici = Placement::a([0.0; 3]);
        // Un objet `fixe` appartient au décor statique.
        let mut caisse = ModeleFixture::default();
        let racine = caisse.ajouter(
            "caisse",
            None,
            [0.0; 3],
            Some(boite([0.0, 0.4, 0.0], [0.3, 0.4, 0.3])),
        );
        caisse.ajouter(
            "caisse-col",
            Some(racine),
            [0.0; 3],
            Some(boite([0.0, 0.4, 0.0], [0.3, 0.4, 0.3])),
        );
        assert_eq!(
            o.ajouter(LAMPE, definition(FIXE, &caisse), &ici),
            Err(ErreurObstacle::PasCassable(Classe::Fixe))
        );
        // Placements non fiables.
        for (placement, champ) in [
            (Placement::a([f64::NAN, 0.0, 0.0]), "position"),
            (Placement::a([0.0, 0.0, 2.0e6]), "position"),
            (
                Placement {
                    rotation: [0.0, 0.0, 0.0, 2.0],
                    ..ici
                },
                "rotation",
            ),
            (
                Placement {
                    rotation: [f32::NAN, 0.0, 0.0, 1.0],
                    ..ici
                },
                "rotation",
            ),
            (Placement { echelle: 0.0, ..ici }, "échelle"),
            (
                Placement {
                    echelle: 100.0,
                    ..ici
                },
                "échelle",
            ),
            (
                Placement {
                    echelle: f64::NAN,
                    ..ici
                },
                "échelle",
            ),
        ] {
            assert_eq!(
                o.ajouter(LAMPE, def_lampadaire(), &placement),
                Err(ErreurObstacle::PlacementRefuse(champ)),
                "{placement:?}"
            );
        }
        assert!(o.is_empty());
        assert_eq!(o.ajouter(LAMPE, def_lampadaire(), &ici), Ok(()));
        assert_eq!(
            o.ajouter(LAMPE, def_lampadaire(), &Placement::a([50.0, 0.0, 0.0])),
            Err(ErreurObstacle::DejaConnu)
        );
        assert_eq!((o.len(), o.contient(LAMPE)), (1, true));
        assert!(o.retirer(LAMPE));
        assert!(!o.retirer(LAMPE));
        assert!(o.is_empty() && o.cases.is_empty());
    }

    #[test]
    fn placement_tourne_et_grille_de_recherche() {
        let table = TableEtats::new();
        let decor = SolAvecBoites::default();
        let mut o = Obstacles::new();
        // Quart de tour autour de +Y (X du modèle vers −Z du monde), échelle 2.
        let r = std::f32::consts::FRAC_1_SQRT_2;
        let placement = Placement {
            position: [100.0, 5.0, -200.0],
            rotation: [0.0, r, 0.0, r],
            echelle: 2.0,
        };
        o.ajouter(LAMPE, def_lampadaire(), &placement).unwrap();
        let b = o.boite_intacte(LAMPE).unwrap();
        let proche = |a: &[f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        assert!(proche(&b.centre, [100.0, 13.0, -200.0]), "{b:?}");
        assert!(proche(&b.demi, [0.4, 8.0, 0.4]), "{b:?}");
        assert!(proche(&b.axes[0], [0.0, 0.0, -1.0]), "{b:?}");
        assert!(proche(&b.axes[1], [0.0, 1.0, 0.0]), "{b:?}");
        // Le socle (30 cm, échelle 2 : 60 cm) passe la hauteur franchie.
        assert!(proche(&o.boite_socle(LAMPE).unwrap().demi, [0.4, 0.3, 0.4]));

        // Objets près des bords des cases de 16 m, et en coordonnées négatives.
        for (id, x, z) in [(1, 15.9, 0.0), (2, -0.1, -0.1), (3, 31.9, 47.9)] {
            o.ajouter(Id(id), def_lampadaire(), &Placement::a([x, 0.0, z]))
                .unwrap();
        }
        let plans = |centre: [f32; 3]| -> Vec<u64> {
            let mut plans = Vec::new();
            o.sol(&decor, &table).plans_contre_boite(
                &Boite {
                    centre: Vec3::from(centre),
                    rotation: Quat::IDENTITY,
                    demi: Vec3::splat(0.5),
                },
                &mut plans,
            );
            plans.iter().map(|p| p.id).collect()
        };
        assert_eq!(plans([16.5, 1.0, 0.0]), vec![1]);
        assert_eq!(plans([0.3, 1.0, 0.3]), vec![2]);
        assert_eq!(plans([32.3, 1.0, 48.3]), vec![3]);
        assert_eq!(plans([100.3, 10.0, -200.3]), vec![LAMPE.0]);
        assert!(plans([100.0, 10.0, -150.0]).is_empty());
        assert!(plans([8.0, 1.0, 8.0]).is_empty());
        // Boîte très grande : toutes les cases, dans l'ordre des cases.
        let mut tous = Vec::new();
        o.sol(&decor, &table).plans_contre_boite(
            &Boite {
                centre: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                demi: Vec3::splat(2_000.0),
            },
            &mut tous,
        );
        assert_eq!(tous.len(), 4);
        assert!(plans([f32::NAN, 0.0, 0.0]).is_empty());
    }
}

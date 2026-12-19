//! Corps des pièces détachées (`destruction.md` § 4.3, points 3, 5 et 6).
//!
//! Après une rupture, chaque pièce de l'objet (`MORCEAU_<n>`, ou l'objet entier) devient un corps : une boîte
//! pleine qui tombe, glisse et s'endort. [`Corps`] tient ces corps pour le serveur. Une pièce endormie est un
//! obstacle des véhicules ([`crate::SolDestruction::avec_corps`]) : le véhicule la pousse et ne s'arrête pas net.
//!
//! ```text
//! let sol = obstacles.sol(&decor, &table).avec_corps(&corps); // avant le pas
//! avancer_monde(dt, &mut entrees, &sol);                      // pas des véhicules
//! obstacles.apres_pas(tick, &vehicules, &mut table);          // ruptures
//! corps.apres_pas(&pas, &obstacles, &mut table, &mut place);  // réveils, naissances, budget, chute, sommeil
//! let publication = publier(&mut table);
//! ```
//!
//! Règles :
//! - **Même entrée = même résultat au bit près** : calcul en `f64` avec `+ − × ÷ sqrt` seulement, ordre fixe
//!   (`BTreeMap` par `(Id, numéro)`), aucun contact entre deux corps.
//! - **Pas d'un corps** : [`SOUS_PAS`] sous-pas par pas fixe. Gravité ; contacts des 8 coins avec le sol
//!   ([`Sol::lancer`] vers le bas) et avec les plans du décor solide ([`Sol::plans_contre_boite`] et les objets
//!   cassables encore solides, lus une fois par pas fixe) ; impulsions une par une avec cumul, contact anticipé,
//!   frottement de Coulomb, sortie d'enfoncement bornée ; puis positions.
//! - **Sommeil** : vitesses sous [`SOMMEIL_VITESSE_M_S`] et [`SOMMEIL_ROTATION_RAD_S`] pendant [`SOMMEIL_S`], avec
//!   un appui. La pièce devient [`EtatMorceau::Endormi`] dans la table. Sans appui, un corps ne s'endort pas.
//! - **Pose d'une pièce** ([`PoseMorceau`]) : la pose du repère du modèle de l'objet, porté par la pièce. Une
//!   pièce qui n'a pas bougé a la pose de l'objet. Un corps se reconstruit depuis (pose, définition, échelle) :
//!   [`Corps::reprendre_objet`].
//! - **Budget** (décision de Boss, 2026-12-19) : une pièce n'est jamais supprimée. Au-delà du budget, le corps
//!   éveillé le plus ancien **presque au repos** est endormi sur place (à égalité : le plus loin des joueurs).
//!   Presque au repos : un appui, et 3 coins portés au moins ou des vitesses sous les seuils du sommeil. Un corps
//!   qui pivote sur un coin n'est pas choisi (un mât figé penché est un défaut visible). Sans corps presque au
//!   repos, le budget déborde jusqu'à 2 × sa valeur ; au-delà, le plus ancien est endormi même en l'air, et le
//!   cas est compté.
//! - **Corps perdu** (décision de Boss) : valeur non finie, corps sous le monde, ou plus de
//!   [`SANS_APPUI_MAX_S`] sans appui. Le corps revient à sa dernière pose avec appui (à défaut : sa pose de
//!   naissance) et s'y endort si la place est libre (`place_libre`, le même test que
//!   [`TableEtats::remettre`]). Place occupée : nouvel essai à chaque pas pendant [`ATTENTE_PLACE_S`], puis la
//!   pièce est posée quand même, et le cas est compté.
//! - **Pièce endormie = obstacle** : impulsion maximale = masse × [`VITESSE_POUSSEE_M_S`]. Identifiant du plan :
//!   [`identifiant_plan`]. Un véhicule qui la touche ou la fait céder la réveille, avec l'impulsion du choc.
//!   Éveillée, elle n'est plus un obstacle.
//! - **Ménage** : un corps dont la ligne n'existe plus, ou d'une autre génération, n'agit jamais (contrôle à
//!   chaque lecture). [`Corps::retirer_objet`] à la remise et au déchargement d'un chunk.
//!
//! Limites du lot 1 : pas de contact entre deux pièces ; une pièce éveillée ne touche pas les véhicules ; les
//! pièces ne cassent pas d'autres objets ; une pièce plus basse que le bas de caisse ne touche pas la caisse.

use std::{
    collections::BTreeMap,
    mem,
    ops::Bound::{Excluded, Unbounded},
};

use bevy::math::Vec3;
use mcf_carte::Id;
use mcf_monde::Obb;
use mcf_vehicule::{AutreChoc, Boite, ChocVehicule, PlanDecor, Sol, Vehicule, plan_boite_contre_boite};

use crate::{
    definition::Definition,
    etat::{EtatMorceau, PIECE_ENTIERE, PoseMorceau, TableEtats},
    obstacles::{
        ADHERENCE, MONDE_MAX_M, Obstacles, RuptureDuPas, boite_vehicule, case_de, cases_proches, croix,
        tourner,
    },
};

/// Nombre maximal de corps (éveillés et endormis). Au-delà, une pièce née reste à sa place, endormie, sans corps.
pub const CORPS_MAX: usize = 65_536;
/// Budget de corps éveillés pour le serveur (Q-E12).
pub const BUDGET_SERVEUR: usize = 1_024;
/// Budget de corps éveillés par auteur de choc (identifiant du véhicule).
pub const BUDGET_AUTEUR: usize = 64;
/// Sous-pas d'un corps par pas fixe.
pub const SOUS_PAS: u32 = 4;
/// Plus grande vitesse d'un corps (m/s).
pub const VITESSE_MAX_M_S: f64 = 60.0;
/// Plus grande vitesse de rotation d'un corps (rad/s).
pub const ROTATION_MAX_RAD_S: f64 = 20.0;
/// Vitesse sous laquelle un corps peut s'endormir (m/s).
pub const SOMMEIL_VITESSE_M_S: f64 = 0.1;
/// Vitesse de rotation sous laquelle un corps peut s'endormir (rad/s).
pub const SOMMEIL_ROTATION_RAD_S: f64 = 0.2;
/// Durée d'immobilité avant le sommeil (s).
pub const SOMMEIL_S: f64 = 2.0;
/// Durée sans appui après laquelle un corps est perdu (s).
pub const SANS_APPUI_MAX_S: f64 = 20.0;
/// Durée des essais de place libre d'un corps perdu (s). Après, il est posé quand même.
pub const ATTENTE_PLACE_S: f64 = 2.0;
/// Une pièce endormie rend au plus « masse × cette vitesse » à un véhicule pendant un pas fixe (m/s).
pub const VITESSE_POUSSEE_M_S: f32 = 4.0;
/// Hauteur sous laquelle un corps est sous le monde (m), par défaut.
pub const PLANCHER_M: f64 = -1_000.0;

/// Passages de la résolution des contacts par sous-pas.
const PASSAGES: usize = 4;
const GRAVITE_M_S2: f64 = 9.81;
/// Frottement d'une pièce sur un sol d'adhérence 1.
const FROTTEMENT: f64 = 0.6;
/// Le lancer vers le sol part de cette hauteur au-dessus du coin (m) : un coin enfoncé est vu.
const DEPART_LANCER_M: f64 = 1.0;
/// Enfoncement toléré (m).
const JEU_M: f64 = 0.005;
/// Part de l'enfoncement retirée par sous-pas.
const PART_SORTIE: f64 = 0.2;
/// Sortie d'enfoncement maximale par contact et par sous-pas (m).
const SORTIE_MAX_M: f64 = 0.05;
/// Un coin plus loin que cette distance derrière un plan du décor ne le touche pas (m) : le plan vaut près de
/// l'obstacle seulement.
const PROFONDEUR_PLAN_M: f64 = 0.5;
/// Marge de la boîte de lecture des plans du décor (m).
const MARGE_DECOR_M: f64 = 0.1;
/// Plans du décor lus par corps et par pas, au plus.
const PLANS_MAX: usize = 16;
/// Coins portés par une surface à partir desquels un corps est presque au repos (budget).
const COINS_REPOS: u8 = 3;
/// Composante verticale minimale de la normale d'un appui : la surface porte le corps.
const NORMALE_APPUI: f64 = 0.5;
/// Demi-taille minimale d'un corps (m).
const DEMI_MIN_M: f64 = 0.005;
/// Glissement sous lequel le frottement n'agit pas (m/s, au carré).
const GLISSE_MIN2: f64 = 1e-12;
/// Plus grand pas fixe accepté (s).
const DT_MAX_S: f32 = 0.1;
/// Pièces endormies contrôlées par pas (ménage tournant).
const MENAGE_PAR_PAS: usize = 256;

type V3 = [f64; 3];
/// Objet et numéro de la pièce.
type Cle = (Id, u8);

fn plus(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn moins(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn fois(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn scalaire(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norme2(a: V3) -> f64 {
    scalaire(a, a)
}

fn vers_f64(v: Vec3) -> V3 {
    [f64::from(v.x), f64::from(v.y), f64::from(v.z)]
}

fn fini3(v: V3) -> bool {
    v.iter().all(|x| x.is_finite())
}

/// Rotation de la table (`f32`) en `f64`, unitaire.
fn rotation_f64(rotation: [f32; 4]) -> [f64; 4] {
    let q = rotation.map(f64::from);
    let norme = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    q.map(|x| x / norme)
}

/// `I⁻¹ · v` : inverse de l'inertie d'une boîte d'axes `axes` (monde), `inv` sur chaque axe.
fn inverse_inertie(axes: &[V3; 3], inv: V3, v: V3) -> V3 {
    let mut sortie = [0.0; 3];
    for (axe, k) in axes.iter().zip(inv) {
        sortie = plus(sortie, fois(*axe, scalaire(*axe, v) * k));
    }
    sortie
}

/// Identifiant du plan ([`PlanDecor::id`]) de la pièce `numero` de l'objet `id`, quand elle dort : le mélange de
/// SplitMix64, une bijection de l'`Id` pour un numéro donné. Le même sur le serveur et sur le client, sans table
/// de numéros.
pub const fn identifiant_plan(id: Id, numero: u8) -> u64 {
    let mut z =
        id.0.wrapping_add((numero as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Réglages des corps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReglagesCorps {
    /// Corps éveillés au plus pour le serveur ([`BUDGET_SERVEUR`]).
    pub budget_serveur: usize,
    /// Corps éveillés au plus par auteur de choc ([`BUDGET_AUTEUR`]).
    pub budget_auteur: usize,
    /// Hauteur sous laquelle un corps est sous le monde (m). Le jeu donne le point le plus bas de sa carte,
    /// moins une marge.
    pub plancher_m: f64,
}

impl Default for ReglagesCorps {
    fn default() -> Self {
        Self {
            budget_serveur: BUDGET_SERVEUR,
            budget_auteur: BUDGET_AUTEUR,
            plancher_m: PLANCHER_M,
        }
    }
}

/// Compteurs depuis la création, pour les mesures et le journal. Ils saturent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompteursCorps {
    /// Corps avec appui endormis sur place par le budget.
    pub endormis_par_budget: u64,
    /// Corps endormis par la borne dure du budget (2 × le budget), même en l'air.
    pub figes_en_l_air: u64,
    /// Corps perdus : valeur non finie.
    pub perdus_non_finis: u64,
    /// Corps perdus : tombés sous le monde.
    pub perdus_sous_le_monde: u64,
    /// Corps perdus : plus de [`SANS_APPUI_MAX_S`] sans appui.
    pub perdus_sans_appui: u64,
    /// Corps perdus posés sur une place occupée, après [`ATTENTE_PLACE_S`] d'essais.
    pub poses_forcees: u64,
    /// Pièces endormies qui ne sont pas un obstacle : leur identifiant de plan est déjà pris.
    pub plans_refuses: u64,
    /// Pièces nées sans corps ([`CORPS_MAX`] atteint, ou pièce sans boîte valide) : elles restent à leur place.
    pub naissances_sans_corps: u64,
}

/// Entrées d'un pas fixe des corps ([`Corps::apres_pas`]).
#[derive(Clone, Copy)]
pub struct PasCorps<'a> {
    /// Tick du serveur.
    pub tick: u64,
    /// Durée du pas fixe (s).
    pub dt: f32,
    /// Décor du jeu : terrain ([`Sol::lancer`]) et obstacles solides ([`Sol::plans_contre_boite`]). Pas
    /// l'enveloppe [`crate::SolDestruction`].
    pub decor: &'a dyn Sol,
    /// Véhicules du pas, après leur pas : identifiant et état.
    pub vehicules: &'a [(u64, &'a Vehicule)],
    /// Positions des joueurs (m). Vide : l'ancienneté seule choisit le corps que le budget endort.
    pub joueurs: &'a [[f64; 3]],
}

/// Contact d'un coin pendant un sous-pas.
#[derive(Debug, Clone, Copy)]
struct ContactCorps {
    /// Numéro du coin (0 à 7).
    coin: u8,
    /// Du centre du corps au coin (monde).
    r: V3,
    /// Normale, de la surface vers le corps.
    n: V3,
    /// Écart au début du sous-pas (m) : négatif, le coin est enfoncé.
    s: f64,
    /// Coefficient de frottement.
    frottement_max: f64,
    /// Inverse de la masse vue par le contact sur sa normale.
    k: f64,
    /// Impulsion normale cumulée (N·s).
    lambda: f64,
    /// Impulsion de frottement cumulée (N·s).
    frottement: V3,
}

/// Cause de la perte d'un corps.
#[derive(Debug, Clone, Copy)]
enum Perte {
    NonFini,
    SousLeMonde,
    SansAppui,
}

/// Phase d'un corps éveillé.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// Le corps est simulé.
    Libre,
    /// Corps perdu, revenu à sa dernière pose sûre : il attend une place libre depuis `attente_s`.
    Perdu { attente_s: f64 },
}

/// Corps d'une pièce : une boîte pleine.
#[derive(Debug, Clone)]
struct Solide {
    /// Génération de la ligne de l'objet.
    generation: u16,
    masse_kg: f64,
    inv_masse: f64,
    /// Inverse de l'inertie sur chaque axe de la boîte.
    inv_inertie: V3,
    /// Demi-tailles de la boîte, à l'échelle (m).
    demi: V3,
    /// Axes de la boîte dans le repère du modèle.
    axes_modele: [V3; 3],
    /// Centre de la boîte dans le repère du modèle, à l'échelle (m).
    centre_modele: V3,
    /// Rayon de la sphère qui contient la boîte (m).
    rayon_m: f64,
    /// Centre de la boîte : le centre de masse (monde, m).
    centre: V3,
    /// Rotation du repère du modèle, porté par la pièce (`[x, y, z, w]`, unitaire).
    rotation: [f64; 4],
    vitesse: V3,
    vitesse_angulaire: V3,
    phase: Phase,
    /// Véhicule auteur du dernier choc.
    auteur: u64,
    /// Tick de la naissance ou du dernier réveil.
    eveil_tick: u64,
    /// Une surface a porté le corps pendant le dernier sous-pas.
    appui: bool,
    /// Nombre de coins portés par une surface pendant le dernier sous-pas.
    coins_en_appui: u8,
    immobile_s: f64,
    sans_appui_s: f64,
    /// Dernière pose avec appui (centre, rotation) ; à défaut, la pose de naissance.
    pose_sure: (V3, [f64; 4]),
}

impl Solide {
    /// Corps de la boîte `boite` (repère du modèle), de masse `masse_kg` à l'échelle 1. La masse suit le volume :
    /// elle est multipliée par le cube de l'échelle. `None` : valeur non finie ou masse nulle.
    fn nouveau(boite: &Obb, masse_kg: f32, echelle: f64, generation: u16) -> Option<Self> {
        let masse = f64::from(masse_kg) * echelle * echelle * echelle;
        let centre_modele = boite.centre.map(|x| x * echelle);
        let fini = boite
            .demi
            .iter()
            .chain(&centre_modele)
            .chain(boite.axes.iter().flatten())
            .all(|x| x.is_finite());
        if !(fini && masse.is_finite() && masse > 0.0) {
            return None;
        }
        let demi = boite.demi.map(|d| (d * echelle).max(DEMI_MIN_M));
        // Boîte pleine de côtés 2·demi : I = m (b² + c²) / 3.
        let inv = |b: f64, c: f64| 3.0 / (masse * (b * b + c * c));
        Some(Self {
            generation,
            masse_kg: masse,
            inv_masse: 1.0 / masse,
            inv_inertie: [
                inv(demi[1], demi[2]),
                inv(demi[0], demi[2]),
                inv(demi[0], demi[1]),
            ],
            demi,
            axes_modele: boite.axes,
            centre_modele,
            rayon_m: norme2(demi).sqrt(),
            centre: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            vitesse: [0.0; 3],
            vitesse_angulaire: [0.0; 3],
            phase: Phase::Libre,
            auteur: 0,
            eveil_tick: 0,
            appui: false,
            coins_en_appui: 0,
            immobile_s: 0.0,
            sans_appui_s: 0.0,
            pose_sure: ([0.0; 3], [0.0, 0.0, 0.0, 1.0]),
        })
    }

    /// Met le corps à la pose (`position`, `rotation`) du repère du modèle.
    fn poser(&mut self, position: V3, rotation: [f64; 4]) {
        self.rotation = rotation;
        self.centre = plus(position, tourner(&rotation, self.centre_modele));
    }

    /// Pose du repère du modèle, porté par la pièce.
    fn pose(&self) -> PoseMorceau {
        PoseMorceau {
            position: moins(self.centre, tourner(&self.rotation, self.centre_modele)),
            rotation: self.rotation.map(|x| x as f32),
        }
    }

    /// Axes de la boîte (monde).
    fn axes(&self) -> [V3; 3] {
        self.axes_modele.map(|a| tourner(&self.rotation, a))
    }

    /// Boîte du corps (monde).
    fn obb(&self) -> Obb {
        Obb {
            centre: self.centre,
            axes: self.axes(),
            demi: self.demi,
        }
    }

    /// Toutes les valeurs sont finies, et le corps est dans le monde.
    fn fini(&self) -> bool {
        self.centre.iter().all(|x| x.abs() <= MONDE_MAX_M)
            && self.rotation.iter().all(|x| x.is_finite())
            && fini3(self.vitesse)
            && fini3(self.vitesse_angulaire)
    }

    /// Vitesses sous les seuils du sommeil.
    fn lent(&self) -> bool {
        norme2(self.vitesse) < SOMMEIL_VITESSE_M_S * SOMMEIL_VITESSE_M_S
            && norme2(self.vitesse_angulaire) < SOMMEIL_ROTATION_RAD_S * SOMMEIL_ROTATION_RAD_S
    }

    /// Corps presque au repos : le budget peut l'endormir sur place sans défaut visible (décision de Boss,
    /// 2026-12-19). Il a un appui, et il repose sur [`COINS_REPOS`] coins au moins ou ses vitesses sont sous les
    /// seuils du sommeil. Un corps qui pivote sur un coin ou sur une arête n'est pas au repos.
    fn presque_au_repos(&self) -> bool {
        self.phase == Phase::Libre && self.appui && (self.coins_en_appui >= COINS_REPOS || self.lent())
    }

    fn arreter(&mut self) {
        self.vitesse = [0.0; 3];
        self.vitesse_angulaire = [0.0; 3];
        self.appui = false;
        self.coins_en_appui = 0;
        self.immobile_s = 0.0;
        self.sans_appui_s = 0.0;
    }

    /// Ramène les vitesses dans leurs bornes.
    fn borner(&mut self) {
        let v2 = norme2(self.vitesse);
        if v2 > VITESSE_MAX_M_S * VITESSE_MAX_M_S {
            self.vitesse = fois(self.vitesse, VITESSE_MAX_M_S / v2.sqrt());
        }
        let w2 = norme2(self.vitesse_angulaire);
        if w2 > ROTATION_MAX_RAD_S * ROTATION_MAX_RAD_S {
            self.vitesse_angulaire = fois(self.vitesse_angulaire, ROTATION_MAX_RAD_S / w2.sqrt());
        }
    }

    /// Impulsion `j` (N·s) au point `centre + r`.
    fn impulsion(&mut self, axes: &[V3; 3], r: V3, j: V3) {
        self.vitesse = plus(self.vitesse, fois(j, self.inv_masse));
        self.vitesse_angulaire = plus(
            self.vitesse_angulaire,
            inverse_inertie(axes, self.inv_inertie, croix(r, j)),
        );
    }

    /// Impulsion d'un choc, puis bornes. Une vitesse non finie après le choc : le corps reste immobile.
    fn choc(&mut self, point: V3, j: V3) {
        if !(fini3(point) && fini3(j)) {
            return;
        }
        let axes = self.axes();
        self.impulsion(&axes, moins(point, self.centre), j);
        self.borner();
        if !(fini3(self.vitesse) && fini3(self.vitesse_angulaire)) {
            self.vitesse = [0.0; 3];
            self.vitesse_angulaire = [0.0; 3];
        }
    }

    /// Choc mou de la naissance : le point `point` du corps prend la vitesse `vitesse`.
    fn choc_mou(&mut self, point: V3, vitesse: V3) {
        if !(fini3(point) && fini3(vitesse)) {
            return;
        }
        let axes = self.axes();
        let r = moins(point, self.centre);
        let ecart = moins(vitesse, plus(self.vitesse, croix(self.vitesse_angulaire, r)));
        // Vitesse du point pour une impulsion J : K·J, avec K·e = e / m + (I⁻¹ (r × e)) × r.
        let mut k = [[0.0; 3]; 3];
        for (i, colonne) in k.iter_mut().enumerate() {
            let mut e = [0.0; 3];
            e[i] = 1.0;
            *colonne = plus(
                fois(e, self.inv_masse),
                croix(inverse_inertie(&axes, self.inv_inertie, croix(r, e)), r),
            );
        }
        // K·J = écart, par la règle de Cramer.
        let det = scalaire(k[0], croix(k[1], k[2]));
        let j = if det.is_finite() && det.abs() > f64::MIN_POSITIVE {
            [
                scalaire(ecart, croix(k[1], k[2])) / det,
                scalaire(k[0], croix(ecart, k[2])) / det,
                scalaire(k[0], croix(k[1], ecart)) / det,
            ]
        } else {
            fois(ecart, self.masse_kg)
        };
        self.choc(point, j);
    }

    /// Contact du coin `coin`, en `centre + r`, avec une surface de normale `n`, à l'écart `s`. `None` : valeur
    /// refusée.
    fn contact(
        &self,
        axes: &[V3; 3],
        coin: u8,
        r: V3,
        n: V3,
        s: f64,
        adherence: f64,
    ) -> Option<ContactCorps> {
        // Un nombre non fini rend la comparaison fausse : il est refusé aussi.
        if !(s.is_finite() && adherence.is_finite() && (norme2(n) - 1.0).abs() <= 1e-2) {
            return None;
        }
        let k = self.inv_masse + scalaire(croix(inverse_inertie(axes, self.inv_inertie, croix(r, n)), r), n);
        (k.is_finite() && k > 0.0).then_some(ContactCorps {
            coin,
            r,
            n,
            s,
            frottement_max: FROTTEMENT * adherence.clamp(0.0, 2.0),
            k,
            lambda: 0.0,
            frottement: [0.0; 3],
        })
    }

    /// Un pas fixe de `dt` s : [`SOUS_PAS`] sous-pas. `plans` : plans du décor solide près du corps.
    fn avancer(&mut self, dt: f64, sol: &dyn Sol, plans: &[PlanDecor], contacts: &mut Vec<ContactCorps>) {
        let h = dt / f64::from(SOUS_PAS);
        // Plus grand trajet d'un coin pendant un sous-pas : les contacts plus proches sont anticipés.
        let portee = (VITESSE_MAX_M_S + ROTATION_MAX_RAD_S * self.rayon_m) * h;
        let mut coins = 0;
        for _ in 0..SOUS_PAS {
            self.vitesse[1] -= GRAVITE_M_S2 * h;
            let axes = self.axes();
            contacts.clear();
            for coin in 0..8_u8 {
                let mut r = [0.0; 3];
                for (i, axe) in axes.iter().enumerate() {
                    let signe = if coin & (1 << i) == 0 { -1.0 } else { 1.0 };
                    r = plus(r, fois(*axe, signe * self.demi[i]));
                }
                let p = plus(self.centre, r);
                // Sol : lancer vers le bas depuis le dessus du coin. L'écart vient de la distance du lancer,
                // pas d'une différence de coordonnées : la précision ne dépend pas de la place sur la carte.
                let origine = Vec3::new(p[0] as f32, (p[1] + DEPART_LANCER_M) as f32, p[2] as f32);
                if let Some(c) = sol.lancer(origine, Vec3::NEG_Y, (DEPART_LANCER_M + portee) as f32) {
                    let n = vers_f64(c.normale);
                    let s = (f64::from(c.distance) - DEPART_LANCER_M) * n[1];
                    if n[1] > 0.1 {
                        contacts.extend(self.contact(&axes, coin, r, n, s, f64::from(c.adherence)));
                    }
                }
                for plan in plans {
                    let n = vers_f64(plan.normale);
                    let s = scalaire(moins(p, vers_f64(plan.point)), n);
                    if s < portee && s > -PROFONDEUR_PLAN_M {
                        contacts.extend(self.contact(&axes, coin, r, n, s, f64::from(plan.adherence)));
                    }
                }
            }
            for _ in 0..PASSAGES {
                for c in contacts.iter_mut() {
                    // Normale. Contact anticipé : le coin peut s'approcher de `s` pendant le sous-pas, pas plus.
                    let u = plus(self.vitesse, croix(self.vitesse_angulaire, c.r));
                    let cible = if c.s > 0.0 { -c.s / h } else { 0.0 };
                    let lambda = (c.lambda + (cible - scalaire(u, c.n)) / c.k).max(0.0);
                    self.impulsion(&axes, c.r, fois(c.n, lambda - c.lambda));
                    c.lambda = lambda;
                    // Frottement de Coulomb, borné par l'impulsion normale cumulée.
                    let u = plus(self.vitesse, croix(self.vitesse_angulaire, c.r));
                    let glisse = moins(u, fois(c.n, scalaire(u, c.n)));
                    let g2 = norme2(glisse);
                    if g2 <= GLISSE_MIN2 {
                        continue;
                    }
                    let g = g2.sqrt();
                    let t = fois(glisse, 1.0 / g);
                    let kt = self.inv_masse
                        + scalaire(
                            croix(inverse_inertie(&axes, self.inv_inertie, croix(c.r, t)), c.r),
                            t,
                        );
                    if !(kt.is_finite() && kt > 0.0) {
                        continue;
                    }
                    let mut f = moins(c.frottement, fois(t, g / kt));
                    let limite = c.frottement_max * c.lambda;
                    let f2 = norme2(f);
                    if f2 > limite * limite {
                        f = fois(f, limite / f2.sqrt());
                    }
                    self.impulsion(&axes, c.r, moins(f, c.frottement));
                    c.frottement = f;
                }
            }
            self.borner();
            // Positions : centre, puis rotation `q + ½·h·ω·q`, ramenée à la norme 1.
            self.centre = plus(self.centre, fois(self.vitesse, h));
            let (w, q) = (self.vitesse_angulaire, self.rotation);
            let k = 0.5 * h;
            let q = [
                q[0] + k * (w[0] * q[3] + w[1] * q[2] - w[2] * q[1]),
                q[1] + k * (w[1] * q[3] + w[2] * q[0] - w[0] * q[2]),
                q[2] + k * (w[2] * q[3] + w[0] * q[1] - w[1] * q[0]),
                q[3] - k * (w[0] * q[0] + w[1] * q[1] + w[2] * q[2]),
            ];
            let norme = q.iter().map(|x| x * x).sum::<f64>().sqrt();
            self.rotation = q.map(|x| x / norme);
            // Sortie d'enfoncement : translation seule, bornée, un contact après l'autre.
            let mut sortie = [0.0; 3];
            for c in contacts.iter() {
                let u = plus(self.vitesse, croix(self.vitesse_angulaire, c.r));
                let s = c.s + scalaire(u, c.n) * h + scalaire(sortie, c.n);
                if s < -JEU_M {
                    sortie = plus(sortie, fois(c.n, (PART_SORTIE * (-s - JEU_M)).min(SORTIE_MAX_M)));
                }
            }
            self.centre = plus(self.centre, sortie);
            // Coins portés : une impulsion normale positive, sur une surface qui porte.
            let porte = |c: &ContactCorps| c.lambda > 0.0 && c.n[1] >= NORMALE_APPUI;
            coins = (0..8_u8)
                .filter(|coin| contacts.iter().any(|c| c.coin == *coin && porte(c)))
                .count();
        }
        self.coins_en_appui = coins as u8;
        self.appui = coins > 0;
    }
}

/// Pièce endormie.
#[derive(Debug, Clone)]
struct Repos {
    solide: Solide,
    /// Pose écrite dans la table.
    pose: PoseMorceau,
    /// Boîte pour les véhicules.
    boite: Boite,
    /// Identifiant du plan. `None` : identifiant déjà pris, la pièce n'est pas un obstacle.
    plan: Option<u64>,
    /// Case de la grille de recherche.
    case: (i32, i32),
}

/// Boîte et masse (kg, à l'échelle 1) de la pièce `numero`.
fn piece(definition: &Definition, numero: u8) -> Option<(Obb, f32)> {
    if let Some(m) = definition.morceau(numero) {
        Some((m.boite, m.masse_kg))
    } else if numero == PIECE_ENTIERE && definition.morceaux.is_empty() {
        definition.boite.zip(definition.fiche.corps().map(|c| c.masse_kg))
    } else {
        None
    }
}

/// La table décrit-elle encore cette pièce : même génération, et l'état attendu (`endormi`) ?
fn piece_valide(table: &TableEtats, (id, numero): Cle, generation: u16, endormi: bool) -> bool {
    table.ligne(id).is_some_and(|l| {
        l.generation == generation
            && l.morceaux.get(&numero).is_some_and(|e| match e {
                EtatMorceau::Libre => !endormi,
                EtatMorceau::Endormi(_) => endormi,
                EtatMorceau::Retire => false,
            })
    })
}

/// Distance au joueur le plus proche, au carré (m²). Sans joueur : 0.
fn eloignement2(s: &Solide, joueurs: &[[f64; 3]]) -> f64 {
    joueurs
        .iter()
        .map(|j| norme2(moins(s.centre, *j)))
        .reduce(f64::min)
        .unwrap_or(0.0)
}

/// Un plan du décor est-il utilisable ? Valeur non finie ou normale non unitaire : refusé.
fn plan_fiable(plan: &PlanDecor) -> bool {
    plan.point.is_finite()
        && plan.adherence.is_finite()
        && (plan.normale.length_squared() - 1.0).abs() <= 1e-2
}

/// La caisse d'un véhicule touche-t-elle le corps ?
fn sous_un_vehicule(s: &Solide, vehicules: &[(u64, &Vehicule)]) -> bool {
    let boite = boite_vehicule(&s.obb());
    vehicules
        .iter()
        .any(|(_, v)| plan_boite_contre_boite(&boite, &v.boite_caisse(), ADHERENCE, 0).is_some())
}

/// Corps des pièces détachées, tenus par le serveur.
#[derive(Debug, Clone, Default)]
pub struct Corps {
    /// Budgets et plancher du monde.
    pub reglages: ReglagesCorps,
    eveilles: BTreeMap<Cle, Solide>,
    endormis: BTreeMap<Cle, Repos>,
    /// Grille de recherche des pièces endormies : clés de chaque case, triées.
    cases: BTreeMap<(i32, i32), Vec<Cle>>,
    /// Identifiant de plan → pièce endormie.
    plans: BTreeMap<u64, Cle>,
    /// Plus grand rayon d'une pièce endormie (m). Il ne diminue pas.
    rayon_max_m: f64,
    compteurs: CompteursCorps,
    /// Dernière pièce endormie contrôlée par le ménage tournant.
    curseur: Option<Cle>,
    tampon_cles: Vec<Cle>,
    tampon_plans: Vec<PlanDecor>,
    tampon_contacts: Vec<ContactCorps>,
}

impl Corps {
    /// Aucun corps.
    pub fn new() -> Self {
        Self::default()
    }

    /// Nombre de corps, éveillés et endormis.
    pub fn len(&self) -> usize {
        self.eveilles.len() + self.endormis.len()
    }

    /// Aucun corps.
    pub fn is_empty(&self) -> bool {
        self.eveilles.is_empty() && self.endormis.is_empty()
    }

    /// Nombre de corps éveillés (corps perdus en attente d'une place compris).
    pub fn nombre_eveilles(&self) -> usize {
        self.eveilles.len()
    }

    /// Nombre de pièces endormies.
    pub fn nombre_endormis(&self) -> usize {
        self.endormis.len()
    }

    /// Compteurs depuis la création.
    pub const fn compteurs(&self) -> CompteursCorps {
        self.compteurs
    }

    /// La pièce `numero` de l'objet `id` est-elle éveillée ? `None` : pas de corps.
    pub fn est_eveille(&self, id: Id, numero: u8) -> Option<bool> {
        let cle = (id, numero);
        if self.eveilles.contains_key(&cle) {
            Some(true)
        } else {
            self.endormis.contains_key(&cle).then_some(false)
        }
    }

    /// Pose de la pièce `numero` de l'objet `id`. Pièce endormie : la pose écrite dans la table.
    pub fn pose(&self, id: Id, numero: u8) -> Option<PoseMorceau> {
        let cle = (id, numero);
        self.eveilles
            .get(&cle)
            .map(Solide::pose)
            .or_else(|| self.endormis.get(&cle).map(|r| r.pose))
    }

    /// Boîte de la pièce `numero` de l'objet `id` (monde).
    pub fn boite(&self, id: Id, numero: u8) -> Option<Obb> {
        let cle = (id, numero);
        self.eveilles
            .get(&cle)
            .or_else(|| self.endormis.get(&cle).map(|r| &r.solide))
            .map(Solide::obb)
    }

    /// Poses des corps éveillés, triées par objet puis par pièce : le contenu des messages de pose du réseau.
    pub fn poses_eveillees(&self) -> impl Iterator<Item = (Id, u8, PoseMorceau)> + '_ {
        self.eveilles
            .iter()
            .map(|((id, numero), s)| (*id, *numero, s.pose()))
    }

    /// Empreinte de l'état de tous les corps, au bit près (FNV-1a) : pour les essais de déterminisme.
    pub fn empreinte(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut ajouter = |x: u64| {
            for octet in x.to_le_bytes() {
                h = (h ^ u64::from(octet)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        let endormis = self.endormis.iter().map(|(c, r)| (c, &r.solide, 1));
        for ((id, numero), s, endormi) in self.eveilles.iter().map(|(c, s)| (c, s, 0)).chain(endormis) {
            ajouter(id.0);
            ajouter(u64::from(*numero));
            ajouter(endormi);
            ajouter(u64::from(s.generation));
            ajouter(s.auteur);
            ajouter(s.eveil_tick);
            ajouter(u64::from(s.appui));
            ajouter(u64::from(s.coins_en_appui));
            let valeurs = s
                .centre
                .iter()
                .chain(&s.rotation)
                .chain(&s.vitesse)
                .chain(&s.vitesse_angulaire)
                .chain([&s.immobile_s, &s.sans_appui_s]);
            for x in valeurs {
                ajouter(x.to_bits());
            }
            if let Phase::Perdu { attente_s } = s.phase {
                ajouter(attente_s.to_bits());
            }
        }
        h
    }

    /// Retire les corps de l'objet `id` (remise de l'objet, chunk déchargé). Rend leur nombre. La table ne
    /// change pas.
    pub fn retirer_objet(&mut self, id: Id) -> usize {
        let plage = (id, u8::MIN)..=(id, u8::MAX);
        let mut cles = mem::take(&mut self.tampon_cles);
        cles.clear();
        cles.extend(self.eveilles.range(plage.clone()).map(|(c, _)| *c));
        cles.extend(self.endormis.range(plage).map(|(c, _)| *c));
        for cle in &cles {
            if self.eveilles.remove(cle).is_none() {
                self.retirer_endormi(*cle);
            }
        }
        let nombre = cles.len();
        cles.clear();
        self.tampon_cles = cles;
        nombre
    }

    /// Reconstruit les corps de l'objet `id` depuis sa ligne dans `table` (chunk rechargé, redémarrage). Rend
    /// leur nombre. Une pièce endormie reprend sa pose et redevient un obstacle. Une pièce libre repart de la
    /// place de l'objet, immobile : sa pose en vol n'est pas dans la table.
    pub fn reprendre_objet(&mut self, id: Id, obstacles: &Obstacles, table: &TableEtats) -> usize {
        self.retirer_objet(id);
        let Some((definition, placement, rotation)) = obstacles.objet_place(id) else {
            return 0;
        };
        let Some(ligne) = table.ligne(id) else {
            return 0;
        };
        let mut nombre = 0;
        for (&numero, etat) in &ligne.morceaux {
            if self.len() >= CORPS_MAX {
                break;
            }
            let Some(mut s) = piece(definition, numero).and_then(|(boite, masse)| {
                Solide::nouveau(&boite, masse, placement.echelle, ligne.generation)
            }) else {
                continue;
            };
            let cle = (id, numero);
            match etat {
                EtatMorceau::Libre => {
                    s.poser(placement.position, *rotation);
                    s.pose_sure = (s.centre, s.rotation);
                    self.eveilles.insert(cle, s);
                }
                EtatMorceau::Endormi(pose) => {
                    s.poser(pose.position, rotation_f64(pose.rotation));
                    s.pose_sure = (s.centre, s.rotation);
                    self.poser_endormi(cle, s, pose, obstacles);
                }
                EtatMorceau::Retire => continue,
            }
            nombre += 1;
        }
        nombre
    }

    /// Un pas fixe des corps. À appeler une fois par pas fixe, après [`Obstacles::apres_pas`] et avant la
    /// publication. Dans l'ordre : ménage, réveil des pièces endormies touchées par un véhicule, naissance des
    /// pièces des ruptures du pas ([`Obstacles::ruptures`]), budget, puis chute et sommeil.
    ///
    /// `place_libre(id, boite)` : la boîte est-elle libre de joueur et de véhicule ? Le même test que
    /// [`TableEtats::remettre`]. Il sert seulement à poser un corps perdu.
    pub fn apres_pas(
        &mut self,
        pas: &PasCorps<'_>,
        obstacles: &Obstacles,
        table: &mut TableEtats,
        place_libre: &mut dyn FnMut(Id, &Obb) -> bool,
    ) {
        self.menage(table);
        for &(vehicule, v) in pas.vehicules {
            for choc in v.decor_cede.iter().chain(&v.decor_touche) {
                let AutreChoc::Decor(plan) = choc.autre else {
                    continue;
                };
                let Some(&cle) = self.plans.get(&plan) else {
                    continue;
                };
                self.reveiller(cle, vehicule, choc, pas.tick, table);
            }
        }
        for rupture in obstacles.ruptures() {
            self.naitre(rupture, obstacles, table, pas.tick);
        }
        self.tenir_budget(pas.joueurs, obstacles, table);
        if pas.dt.is_finite() && pas.dt > 0.0 && pas.dt <= DT_MAX_S {
            self.avancer(pas, obstacles, table, place_libre);
        }
    }

    /// Ajoute à `sortie` les plans des pièces endormies qui touchent `boite`, dans l'état de `table`.
    pub(crate) fn plans(&self, table: &TableEtats, boite: &Boite, sortie: &mut Vec<PlanDecor>) {
        if self.endormis.is_empty() {
            return;
        }
        let portee = f64::from(boite.demi.length()) + self.rayon_max_m;
        let (x, z) = (f64::from(boite.centre.x), f64::from(boite.centre.z));
        cases_proches(&self.cases, x, z, portee, |cles: &[Cle]| {
            for cle in cles {
                let Some(repos) = self.endormis.get(cle) else {
                    continue;
                };
                let Some(plan) = repos.plan else {
                    continue;
                };
                if !piece_valide(table, *cle, repos.solide.generation, true) {
                    continue;
                }
                sortie.extend(plan_boite_contre_boite(&repos.boite, boite, ADHERENCE, plan));
            }
        });
    }

    /// Impulsion maximale (N·s) du plan `plan`, s'il est celui d'une pièce endormie : masse ×
    /// [`VITESSE_POUSSEE_M_S`].
    pub(crate) fn maximum_ns(&self, plan: u64, table: &TableEtats) -> Option<f32> {
        let cle = self.plans.get(&plan)?;
        let repos = self.endormis.get(cle)?;
        piece_valide(table, *cle, repos.solide.generation, true)
            .then(|| (repos.solide.masse_kg * f64::from(VITESSE_POUSSEE_M_S)) as f32)
    }

    /// Retire les corps que la table ne décrit plus : tous les corps éveillés, et [`MENAGE_PAR_PAS`] pièces
    /// endormies par pas, à tour de rôle (une pièce endormie périmée n'agit déjà plus : contrôle à la lecture).
    fn menage(&mut self, table: &TableEtats) {
        let mut cles = mem::take(&mut self.tampon_cles);
        cles.clear();
        cles.extend(
            self.eveilles
                .iter()
                .filter(|(c, s)| !piece_valide(table, **c, s.generation, false))
                .map(|(c, _)| *c),
        );
        for cle in &cles {
            self.eveilles.remove(cle);
        }
        cles.clear();
        let debut = self.curseur.map_or(Unbounded, Excluded);
        let mut lus = 0;
        for (cle, repos) in self.endormis.range((debut, Unbounded)).take(MENAGE_PAR_PAS) {
            lus += 1;
            self.curseur = Some(*cle);
            if !piece_valide(table, *cle, repos.solide.generation, true) {
                cles.push(*cle);
            }
        }
        if lus < MENAGE_PAR_PAS {
            self.curseur = None;
        }
        for cle in &cles {
            self.retirer_endormi(*cle);
        }
        cles.clear();
        self.tampon_cles = cles;
    }

    /// Retire la pièce endormie `cle` de la grille et des plans.
    fn retirer_endormi(&mut self, cle: Cle) -> Option<Repos> {
        let repos = self.endormis.remove(&cle)?;
        if let Some(liste) = self.cases.get_mut(&repos.case) {
            liste.retain(|c| *c != cle);
            if liste.is_empty() {
                self.cases.remove(&repos.case);
            }
        }
        if let Some(plan) = repos.plan {
            self.plans.remove(&plan);
        }
        Some(repos)
    }

    /// Endort le corps `solide` à sa pose : la pièce devient [`EtatMorceau::Endormi`] dans la table. `false` :
    /// la table refuse (ligne disparue), le corps est retiré.
    fn endormir(&mut self, cle: Cle, solide: Solide, obstacles: &Obstacles, table: &mut TableEtats) -> bool {
        let pose = solide.pose();
        let change = table.changer_morceau(cle.0, solide.generation, cle.1, EtatMorceau::Endormi(pose));
        if change.is_err() {
            return false;
        }
        self.poser_endormi(cle, solide, &pose, obstacles);
        true
    }

    /// Range le corps `solide` avec les pièces endormies, à la pose `pose` de la table. Le corps prend exactement
    /// l'état que la table décrit (rotation en `f32`) : un corps reconstruit depuis la table est le même.
    fn poser_endormi(&mut self, cle: Cle, mut solide: Solide, pose: &PoseMorceau, obstacles: &Obstacles) {
        solide.poser(pose.position, rotation_f64(pose.rotation));
        solide.arreter();
        solide.phase = Phase::Libre;
        let plan = identifiant_plan(cle.0, cle.1);
        let plan = if self.plans.contains_key(&plan) || obstacles.contient(Id(plan)) {
            self.compteurs.plans_refuses = self.compteurs.plans_refuses.saturating_add(1);
            None
        } else {
            self.plans.insert(plan, cle);
            Some(plan)
        };
        let case = case_de(solide.centre[0], solide.centre[2]);
        let liste = self.cases.entry(case).or_default();
        if let Err(place) = liste.binary_search(&cle) {
            liste.insert(place, cle);
        }
        self.rayon_max_m = self.rayon_max_m.max(solide.rayon_m);
        let repos = Repos {
            boite: boite_vehicule(&solide.obb()),
            solide,
            pose: *pose,
            plan,
            case,
        };
        self.endormis.insert(cle, repos);
    }

    /// Réveille la pièce endormie `cle`, touchée par `vehicule` : elle reçoit l'impulsion du choc au point du
    /// choc, et elle n'est plus un obstacle.
    fn reveiller(&mut self, cle: Cle, vehicule: u64, choc: &ChocVehicule, tick: u64, table: &mut TableEtats) {
        let Some(repos) = self.retirer_endormi(cle) else {
            return;
        };
        let mut solide = repos.solide;
        let libre = table.changer_morceau(cle.0, solide.generation, cle.1, EtatMorceau::Libre);
        if !matches!(libre, Ok(true)) {
            // Ligne disparue ou pièce déjà libre dans la table : ce corps est périmé.
            return;
        }
        // Normale du choc : de la pièce vers le véhicule. La pièce reçoit l'impulsion opposée.
        let impulsion = f64::from(choc.impulsion_ns);
        if impulsion.is_finite() && impulsion > 0.0 {
            solide.choc(vers_f64(choc.point), fois(vers_f64(choc.normale), -impulsion));
        }
        solide.auteur = vehicule;
        solide.eveil_tick = tick;
        self.eveilles.insert(cle, solide);
    }

    /// Fait naître les corps des pièces libres de l'objet cassé `rupture.objet`.
    fn naitre(&mut self, rupture: &RuptureDuPas, obstacles: &Obstacles, table: &mut TableEtats, tick: u64) {
        let Some((definition, placement, rotation)) = obstacles.objet_place(rupture.objet) else {
            return;
        };
        let Some(ligne) = table.ligne(rupture.objet) else {
            return;
        };
        let generation = ligne.generation;
        let mut cles = mem::take(&mut self.tampon_cles);
        cles.clear();
        cles.extend(
            ligne
                .morceaux
                .iter()
                .filter(|(_, e)| **e == EtatMorceau::Libre)
                .map(|(numero, _)| (rupture.objet, *numero)),
        );
        for &cle in &cles {
            if self.eveilles.contains_key(&cle) || self.endormis.contains_key(&cle) {
                continue;
            }
            let solide = piece(definition, cle.1)
                .filter(|_| self.len() < CORPS_MAX)
                .and_then(|(boite, masse)| Solide::nouveau(&boite, masse, placement.echelle, generation));
            if let Some(mut s) = solide {
                s.poser(placement.position, *rotation);
                s.pose_sure = (s.centre, s.rotation);
                s.choc_mou(vers_f64(rupture.point), vers_f64(rupture.vitesse));
                s.auteur = rupture.vehicule;
                s.eveil_tick = tick;
                self.eveilles.insert(cle, s);
            } else {
                // Pas de corps : la pièce reste à la place de l'objet, endormie. Elle n'est pas un obstacle.
                self.compteurs.naissances_sans_corps = self.compteurs.naissances_sans_corps.saturating_add(1);
                let pose = PoseMorceau {
                    position: placement.position,
                    rotation: rotation.map(|x| x as f32),
                };
                // Refus de la table (ligne disparue) : rien à faire, la pièce n'existe plus.
                let _ = table.changer_morceau(cle.0, generation, cle.1, EtatMorceau::Endormi(pose));
            }
        }
        cles.clear();
        self.tampon_cles = cles;
    }

    /// Tient les budgets de corps éveillés : par auteur, puis pour le serveur.
    fn tenir_budget(&mut self, joueurs: &[[f64; 3]], obstacles: &Obstacles, table: &mut TableEtats) {
        let (serveur, auteur) = (self.reglages.budget_serveur, self.reglages.budget_auteur);
        if self.eveilles.len() <= serveur.min(auteur) {
            return;
        }
        let mut nombres: BTreeMap<u64, usize> = BTreeMap::new();
        for s in self.eveilles.values() {
            *nombres.entry(s.auteur).or_default() += 1;
        }
        for (a, mut nombre) in nombres {
            while nombre > auteur && self.endormir_un(Some(a), nombre, auteur, joueurs, obstacles, table) {
                nombre -= 1;
            }
        }
        while self.eveilles.len() > serveur
            && self.endormir_un(None, self.eveilles.len(), serveur, joueurs, obstacles, table)
        {}
    }

    /// Endort un corps éveillé de `auteur` (`None` : tous les auteurs), parce que leur nombre `nombre` dépasse
    /// `budget`. D'abord le plus ancien presque au repos ([`Solide::presque_au_repos`]) ; sans un tel corps, le
    /// plus ancien seulement si `nombre` dépasse 2 × `budget`. À égalité d'ancienneté : le plus loin des joueurs,
    /// puis l'ordre
    /// `(Id, numéro)`. Rend `false` si aucun corps ne sort des corps éveillés.
    fn endormir_un(
        &mut self,
        auteur: Option<u64>,
        nombre: usize,
        budget: usize,
        joueurs: &[[f64; 3]],
        obstacles: &Obstacles,
        table: &mut TableEtats,
    ) -> bool {
        let choisir = |au_repos: bool| -> Option<Cle> {
            self.eveilles
                .iter()
                .filter(|(_, s)| auteur.is_none_or(|a| s.auteur == a))
                .filter(|(_, s)| !au_repos || s.presque_au_repos())
                .min_by(|(ca, a), (cb, b)| {
                    a.eveil_tick
                        .cmp(&b.eveil_tick)
                        .then_with(|| eloignement2(b, joueurs).total_cmp(&eloignement2(a, joueurs)))
                        .then_with(|| ca.cmp(cb))
                })
                .map(|(c, _)| *c)
        };
        let (cle, en_l_air) = match choisir(true) {
            Some(cle) => (cle, false),
            None if nombre > budget.saturating_mul(2) => match choisir(false) {
                Some(cle) => (cle, true),
                None => return false,
            },
            None => return false,
        };
        let Some(solide) = self.eveilles.remove(&cle) else {
            return false;
        };
        if self.endormir(cle, solide, obstacles, table) {
            let compteur = if en_l_air {
                &mut self.compteurs.figes_en_l_air
            } else {
                &mut self.compteurs.endormis_par_budget
            };
            *compteur = compteur.saturating_add(1);
        }
        true
    }

    /// Chute, sommeil et corps perdus des corps éveillés.
    fn avancer(
        &mut self,
        pas: &PasCorps<'_>,
        obstacles: &Obstacles,
        table: &mut TableEtats,
        place_libre: &mut dyn FnMut(Id, &Obb) -> bool,
    ) {
        let dt = f64::from(pas.dt);
        let mut cles = mem::take(&mut self.tampon_cles);
        let mut plans = mem::take(&mut self.tampon_plans);
        let mut contacts = mem::take(&mut self.tampon_contacts);
        cles.clear();
        cles.extend(self.eveilles.keys().copied());
        for &cle in &cles {
            let Some(s) = self.eveilles.get_mut(&cle) else {
                continue;
            };
            if s.phase == Phase::Libre {
                // Plans du décor solide, lus une fois par pas fixe : boîte gonflée du trajet du pas.
                let vitesse = norme2(s.vitesse).sqrt() + norme2(s.vitesse_angulaire).sqrt() * s.rayon_m;
                let marge = (vitesse + GRAVITE_M_S2 * dt) * dt + MARGE_DECOR_M;
                let mut boite = boite_vehicule(&s.obb());
                boite.demi += Vec3::splat(marge as f32);
                plans.clear();
                pas.decor.plans_contre_boite(&boite, &mut plans);
                let du_decor = plans.len();
                obstacles.plans(table, &boite, &mut plans);
                // La pièce ne touche pas ce qui reste de son objet (le socle).
                let mut rang = 0;
                plans.retain(|p| {
                    rang += 1;
                    (rang <= du_decor || p.id != cle.0.0) && plan_fiable(p)
                });
                plans.sort_by_key(|p| p.id);
                plans.truncate(PLANS_MAX);
                s.avancer(dt, pas.decor, &plans, &mut contacts);

                let perte = if !s.fini() {
                    Some(Perte::NonFini)
                } else if s.centre[1] < self.reglages.plancher_m {
                    Some(Perte::SousLeMonde)
                } else {
                    if s.appui {
                        s.sans_appui_s = 0.0;
                        s.pose_sure = (s.centre, s.rotation);
                    } else {
                        s.sans_appui_s += dt;
                    }
                    (s.sans_appui_s > SANS_APPUI_MAX_S).then_some(Perte::SansAppui)
                };
                if let Some(perte) = perte {
                    let compteur = match perte {
                        Perte::NonFini => &mut self.compteurs.perdus_non_finis,
                        Perte::SousLeMonde => &mut self.compteurs.perdus_sous_le_monde,
                        Perte::SansAppui => &mut self.compteurs.perdus_sans_appui,
                    };
                    *compteur = compteur.saturating_add(1);
                    // Retour à la dernière pose sûre. Le corps attend une place libre : il n'est plus simulé.
                    (s.centre, s.rotation) = s.pose_sure;
                    s.arreter();
                    s.phase = Phase::Perdu { attente_s: 0.0 };
                } else {
                    s.immobile_s = if s.lent() && s.appui {
                        s.immobile_s + dt
                    } else {
                        0.0
                    };
                }
            }
            let dormir = match s.phase {
                Phase::Perdu { attente_s } => {
                    let libre = place_libre(cle.0, &s.obb());
                    if !libre && attente_s < ATTENTE_PLACE_S {
                        s.phase = Phase::Perdu {
                            attente_s: attente_s + dt,
                        };
                        false
                    } else {
                        if !libre {
                            self.compteurs.poses_forcees = self.compteurs.poses_forcees.saturating_add(1);
                        }
                        true
                    }
                }
                // Une pièce sous la caisse d'un véhicule ne s'endort pas : obstacle, elle le pousserait.
                Phase::Libre => s.immobile_s >= SOMMEIL_S && !sous_un_vehicule(s, pas.vehicules),
            };
            if !dormir {
                continue;
            }
            let Some(solide) = self.eveilles.remove(&cle) else {
                continue;
            };
            self.endormir(cle, solide, obstacles, table);
        }
        cles.clear();
        plans.clear();
        contacts.clear();
        self.tampon_cles = cles;
        self.tampon_plans = plans;
        self.tampon_contacts = contacts;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{sync::Arc, time::Instant};

    use bevy::math::Quat;
    use mcf_vehicule::{
        Commandes, Contact, EtatDynamique, Fiche as FicheVehicule, Preferences, SolAvecBoites, fiche::BERLINE,
    };

    use super::*;
    use crate::{
        etat::{EtatObjet, Publication, Rupture},
        fiche::Fiche,
        fixture::{FICHE_LAMPADAIRE, ModeleFixture, boite, lampadaire},
        obstacles::{Placement, publier},
    };

    /// Pas fixe du serveur (30 par seconde).
    const DT: f32 = 1.0 / 30.0;
    /// `Vehicule::avancer` donne l'identifiant 0 au véhicule.
    const VOITURE: u64 = 0;
    const LAMPE: Id = Id(0x1A3F_0000_0000_0042);
    /// Numéro de la seule pièce des objets d'essai (`MORCEAU_1`).
    const PIECE: u8 = 1;

    fn definition(modele: &ModeleFixture) -> Arc<Definition> {
        let fiche = Fiche::lire(FICHE_LAMPADAIRE.as_bytes()).unwrap();
        Arc::new(Definition::lire("essai.glb", fiche, &modele.glb()).unwrap())
    }

    /// Lampadaire d'essai : pièce de 1,4 × 7,7 × 0,3 m, posée sur le socle (0,3 m).
    fn def_lampadaire() -> Arc<Definition> {
        definition(&lampadaire())
    }

    /// Borne d'essai : la fiche du lampadaire, avec une pièce de 0,6 × 1 × 0,6 m. Plus haute que le bas de
    /// caisse dans toutes ses poses : une voiture la touche toujours.
    fn def_borne() -> Arc<Definition> {
        let mut m = lampadaire();
        let col = m.indice("MORCEAU_1-col").unwrap();
        m.noeuds[col].maillage = Some(boite([0.0, 0.5, 0.0], [0.3, 0.5, 0.3]));
        definition(&m)
    }

    /// Berline de référence ramenée à 1 400 kg, posée en `origine`, lancée à `vitesse` m/s vers −Z.
    fn vehicule_en(origine: Vec3, vitesse: f32) -> Vehicule {
        let mut fiche = FicheVehicule::lire(BERLINE.as_bytes()).unwrap();
        fiche.masse_kg = 1_400.0;
        let mut v = Vehicule::nouveau(Arc::new(fiche), origine, Quat::IDENTITY);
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

    /// Hauteur du coin le plus bas de la boîte (m).
    fn bas_m(boite: &Obb) -> f64 {
        boite.centre[1]
            - boite
                .axes
                .iter()
                .zip(&boite.demi)
                .map(|(a, d)| a[1].abs() * d)
                .sum::<f64>()
    }

    /// Décor sans sol : tout tombe.
    struct SansSol;

    impl Sol for SansSol {
        fn lancer(&self, _: Vec3, _: Vec3, _: f32) -> Option<Contact> {
            None
        }
    }

    /// Une berline, un décor, des objets cassables, la table et les corps du serveur.
    struct Scene {
        obstacles: Obstacles,
        corps: Corps,
        table: TableEtats,
        v: Vehicule,
        decor: Box<dyn Sol>,
        tick: u64,
        /// Réponse du test de place libre.
        place_libre: bool,
        /// Nombre d'appels du test de place libre.
        essais_de_place: u32,
    }

    impl Scene {
        fn nouvelle(v: Vehicule) -> Self {
            Self {
                obstacles: Obstacles::new(),
                corps: Corps::new(),
                table: TableEtats::new(),
                v,
                decor: Box::new(SolAvecBoites::default()),
                tick: 0,
                place_libre: true,
                essais_de_place: 0,
            }
        }

        fn ajouter(&mut self, id: Id, definition: Arc<Definition>, position: [f64; 3]) {
            self.obstacles
                .ajouter(id, definition, &Placement::a(position))
                .unwrap();
        }

        /// Casse l'objet `id` sans véhicule : rupture dans la table, puis naissance des pièces. Le point à
        /// 0,5 m au-dessus du pied prend la vitesse `vitesse`.
        fn casser(&mut self, id: Id, vitesse: Vec3) {
            let (definition, placement, _) = self.obstacles.objet_place(id).unwrap();
            let (definition, position) = (definition.clone(), placement.position);
            let rupture = Rupture {
                tick: self.tick,
                impulsion_ns: 6_000.0,
                cause: None,
                position,
                boite_avant: *self.obstacles.boite_intacte(id).unwrap(),
                boite_apres: self.obstacles.boite_socle(id).copied(),
            };
            self.table.casser(id, &definition, &rupture).unwrap();
            let rupture = RuptureDuPas {
                objet: id,
                vehicule: VOITURE,
                point: Vec3::new(position[0] as f32, position[1] as f32 + 0.5, position[2] as f32),
                vitesse,
            };
            self.corps
                .naitre(&rupture, &self.obstacles, &mut self.table, self.tick);
        }

        /// Un pas fixe du serveur : véhicule (si `voiture`), ruptures, corps, publication.
        fn pas(&mut self, voiture: bool) -> Publication {
            if voiture {
                let sol = self
                    .obstacles
                    .sol(&*self.decor, &self.table)
                    .avec_corps(&self.corps);
                self.v
                    .avancer(DT, Commandes::default(), &Preferences::default(), &sol);
            }
            let liste = [(VOITURE, &self.v)];
            let vehicules = if voiture { &liste[..] } else { &liste[..0] };
            self.obstacles.apres_pas(self.tick, vehicules, &mut self.table);
            let pas = PasCorps {
                tick: self.tick,
                dt: DT,
                decor: &*self.decor,
                vehicules,
                joueurs: &[],
            };
            let (libre, essais) = (self.place_libre, &mut self.essais_de_place);
            self.corps
                .apres_pas(&pas, &self.obstacles, &mut self.table, &mut |_, _| {
                    *essais += 1;
                    libre
                });
            self.tick += 1;
            publier(&mut self.table)
        }

        fn etat_piece(&self, id: Id) -> EtatMorceau {
            self.table.ligne(id).unwrap().morceaux[&PIECE]
        }

        fn endormie(&self, id: Id) -> Option<PoseMorceau> {
            match self.etat_piece(id) {
                EtatMorceau::Endormi(pose) => Some(pose),
                _ => None,
            }
        }

        /// Plans des pièces endormies de l'objet `id` vus par un véhicule près de la pièce.
        fn plans_de_la_piece(&self, id: Id) -> Vec<PlanDecor> {
            let b = self.corps.boite(id, PIECE).unwrap();
            let autour = Boite {
                centre: Vec3::new(b.centre[0] as f32, b.centre[1] as f32, b.centre[2] as f32),
                rotation: Quat::IDENTITY,
                demi: Vec3::splat(1.0),
            };
            let sol = self
                .obstacles
                .sol(&*self.decor, &self.table)
                .avec_corps(&self.corps);
            let mut plans = Vec::new();
            sol.plans_contre_boite(&autour, &mut plans);
            plans
        }

        /// Remplace la voiture : elle roule à `vitesse` m/s vers −Z, droit sur la pièce de l'objet `id`, d'une
        /// distance de `recul` m.
        fn viser(&mut self, id: Id, recul: f32, vitesse: f32) {
            let b = self.corps.boite(id, PIECE).unwrap();
            let origine = Vec3::new(b.centre[0] as f32, 0.0, b.centre[2] as f32 + recul);
            self.v = vehicule_en(origine, vitesse);
        }
    }

    /// Scène de la rue : une berline à 50 km/h, l'objet [`LAMPE`] à 1 m devant elle.
    fn scene_rue(definition: Arc<Definition>) -> Scene {
        let v = vehicule_en(Vec3::ZERO, 50.0 / 3.6);
        let pied = [0.0, 0.0, f64::from(avant_z(&v) - 1.0 - 0.2)];
        let mut s = Scene::nouvelle(v);
        s.ajouter(LAMPE, definition, pied);
        s
    }

    #[test]
    fn chute_du_mat_puis_sommeil_sur_le_sol() {
        let mut s = scene_rue(def_lampadaire());
        let (mut rupture, mut sommeil) = (None, None);
        for pas in 0..600 {
            s.pas(true);
            if rupture.is_none() && s.table.etat(LAMPE) == EtatObjet::Casse {
                rupture = Some(pas);
                assert_eq!(s.corps.nombre_eveilles(), 1, "la pièce naît au pas de la rupture");
                assert_eq!(s.etat_piece(LAMPE), EtatMorceau::Libre);
                assert_eq!(s.corps.est_eveille(LAMPE, PIECE), Some(true));
            }
            if rupture.is_some() && sommeil.is_none() && s.corps.nombre_eveilles() == 0 {
                sommeil = Some(pas);
            }
        }
        let rupture = rupture.expect("le lampadaire doit céder");
        let sommeil = sommeil.expect("le mât doit s'endormir en moins de 600 pas");
        // Aucun corps éveillé au repos ; la pièce endormie est posée sur le sol, couchée.
        assert_eq!((s.corps.nombre_eveilles(), s.corps.nombre_endormis()), (0, 1));
        let pose = s.endormie(LAMPE).expect("pièce endormie dans la table");
        assert_eq!(s.corps.pose(LAMPE, PIECE), Some(pose));
        let boite = s.corps.boite(LAMPE, PIECE).unwrap();
        println!(
            "mât : rupture au pas {rupture}, sommeil au pas {sommeil}, centre {:?}, bas {:.4} m, pose {pose:?}",
            boite.centre,
            bas_m(&boite)
        );
        assert!(
            (-0.02..=0.02).contains(&bas_m(&boite)),
            "bas du mât : {} m",
            bas_m(&boite)
        );
        assert!(
            boite.centre[1] < 1.0,
            "le mât est couché : centre à {} m",
            boite.centre[1]
        );
        assert_eq!(s.corps.compteurs(), CompteursCorps::default());
        assert_eq!(s.corps.poses_eveillees().count(), 0);
    }

    /// Mesure : une voiture à 36 km/h roule sur le mât couché (0,3 m de haut, près du bas de caisse).
    #[test]
    fn voiture_sur_le_mat_couche_ne_s_arrete_pas() {
        let mut s = scene_rue(def_lampadaire());
        for _ in 0..400 {
            s.pas(true);
        }
        let avant = s.endormie(LAMPE).expect("le mât dort");
        let boite = s.corps.boite(LAMPE, PIECE).unwrap();
        s.viser(LAMPE, 8.0, 10.0);
        let (mut reveil, mut vitesse_min) = (None, f32::MAX);
        for pas in 0..60 {
            s.pas(true);
            vitesse_min = vitesse_min.min(s.v.vitesse.length());
            if reveil.is_none() && s.etat_piece(LAMPE) == EtatMorceau::Libre {
                reveil = Some(pas);
            }
        }
        println!(
            "mât couché : boîte {boite:?}, bas de caisse {:.3} m, réveil au pas {reveil:?}, vitesse minimale de la \
             voiture {vitesse_min:.3} m/s (10 m/s au départ), pose avant {:?}",
            s.v.boite_caisse().centre.y - s.v.boite_caisse().demi.y,
            avant.position
        );
        assert!(
            vitesse_min > 8.0,
            "la voiture ne s'arrête pas net : {vitesse_min} m/s"
        );
    }

    /// Scénario complet : rupture par une voiture, chute, sommeil, puis une seconde voiture pousse la pièce.
    fn scenario() -> (EtatDynamique, TableEtats, u64, String, Vec<Publication>, [u32; 3]) {
        let mut s = scene_rue(def_borne());
        // Nombre de sommeils, de réveils, et pas du premier sommeil.
        let mut suivi = [0_u32; 3];
        let mut endormie = false;
        let publications = (0..600)
            .map(|pas| {
                let publication = s.pas(true);
                let dort = s.table.ligne(LAMPE).is_some() && s.endormie(LAMPE).is_some();
                if dort && !endormie {
                    suivi[0] += 1;
                    if suivi[0] == 1 {
                        suivi[2] = pas;
                        s.viser(LAMPE, 6.0, 10.0);
                    }
                }
                if !dort && endormie {
                    suivi[1] += 1;
                }
                endormie = dort;
                publication
            })
            .collect();
        (
            s.v.etat_dynamique(),
            s.table.clone(),
            s.corps.empreinte(),
            format!("{:?}", s.corps),
            publications,
            suivi,
        )
    }

    #[test]
    fn six_cents_pas_deux_fois_bit_a_bit() {
        let a = scenario();
        println!(
            "scénario : {} sommeil(s), {} réveil(s), premier sommeil au pas {}, empreinte {:#018x}",
            a.5[0], a.5[1], a.5[2], a.2
        );
        assert_eq!(
            a.5[0], 2,
            "la pièce s'endort, la seconde voiture la réveille, elle se rendort"
        );
        assert_eq!(a.5[1], 1);
        assert!(
            a.4.iter().filter(|p| !p.is_empty()).count() >= 4,
            "rupture, sommeil, réveil, sommeil"
        );
        let b = scenario();
        assert_eq!(a.2, b.2, "empreinte des corps");
        assert_eq!(a, b);
    }

    #[test]
    fn morceau_endormi_pousse_par_une_voiture() {
        let mut s = Scene::nouvelle(vehicule_en(Vec3::ZERO, 0.0));
        s.ajouter(LAMPE, def_borne(), [0.0, 0.0, -20.0]);
        s.casser(LAMPE, Vec3::ZERO);
        for _ in 0..90 {
            s.pas(false);
        }
        let avant = s.endormie(LAMPE).expect("la borne dort après 3 s");
        let masse = s
            .obstacles
            .objet_place(LAMPE)
            .unwrap()
            .0
            .morceau(PIECE)
            .unwrap()
            .masse_kg;

        // Pas de double collider : un seul plan, celui de la pièce, avec un maximum borné par sa masse.
        let plans = s.plans_de_la_piece(LAMPE);
        assert_eq!(plans.len(), 1);
        let plan = identifiant_plan(LAMPE, PIECE);
        assert_eq!(plans[0].id, plan);
        let maximum = s
            .obstacles
            .sol(&*s.decor, &s.table)
            .avec_corps(&s.corps)
            .impulsion_max_vehicule_ns(plan, VOITURE);
        assert_eq!(maximum, masse * VITESSE_POUSSEE_M_S);

        // Une voiture à 36 km/h arrive sur la pièce.
        s.viser(LAMPE, 6.0, 10.0);
        let mut reveil = None;
        let mut avant_le_choc = 0.0;
        for pas in 0..400 {
            if reveil.is_none() {
                avant_le_choc = s.v.vitesse.length();
            }
            s.pas(true);
            if reveil.is_none() && s.etat_piece(LAMPE) == EtatMorceau::Libre {
                let choc = s.v.decor_cede.iter().chain(&s.v.decor_touche).next().cloned();
                reveil = Some((pas, s.v.vitesse.length(), choc));
                assert_eq!(s.corps.est_eveille(LAMPE, PIECE), Some(true));
                assert!(
                    s.plans_de_la_piece(LAMPE).is_empty(),
                    "pièce éveillée : plus d'obstacle"
                );
            }
        }
        let (pas, vitesse, choc) = reveil.expect("la voiture touche la pièce");
        let apres = s.endormie(LAMPE).expect("la pièce se rendort");
        println!(
            "pièce de {masse} kg, maximum {maximum} N·s : réveil au pas {pas}, voiture à {vitesse:.3} m/s après \
             le choc ({avant_le_choc:.3} m/s avant), choc {choc:?}, pose avant {:?}, après {:?}",
            avant.position, apres.position
        );
        // La voiture ne s'arrête pas net : elle perd « maximum / masse » au plus, et le roulement d'un pas.
        assert!(
            vitesse > avant_le_choc - maximum / 1_400.0 - 0.2,
            "voiture à {vitesse} m/s après le choc, {avant_le_choc} m/s avant"
        );
        assert!(
            apres.position[2] < avant.position[2] - 0.2,
            "la pièce a été poussée vers −Z"
        );
        assert_eq!(s.plans_de_la_piece(LAMPE).len(), 1);
        assert_eq!(s.corps.compteurs(), CompteursCorps::default());
    }

    /// Trois lampadaires d'essai, à 20 m l'un de l'autre, à la hauteur `y`.
    fn scene_budget(budget: usize, y: f64, nombre: u64) -> (Scene, Vec<Id>) {
        let mut s = Scene::nouvelle(vehicule_en(Vec3::ZERO, 0.0));
        s.corps.reglages.budget_serveur = budget;
        let ids: Vec<Id> = (0..nombre).map(|i| Id(0x5000 + i)).collect();
        for (i, id) in ids.iter().enumerate() {
            s.ajouter(*id, def_lampadaire(), [20.0 * i as f64, y, -30.0]);
        }
        (s, ids)
    }

    #[test]
    fn budget_a_2_trois_ruptures_aucune_piece_perdue() {
        let (mut s, ids) = scene_budget(2, 0.0, 3);
        s.casser(ids[0], Vec3::ZERO);
        for _ in 0..15 {
            s.pas(false);
        }
        s.casser(ids[1], Vec3::ZERO);
        for _ in 0..15 {
            s.pas(false);
        }
        assert_eq!((s.corps.nombre_eveilles(), s.corps.nombre_endormis()), (2, 0));
        s.casser(ids[2], Vec3::ZERO);
        s.pas(false);
        // Le budget endort sur place le plus ancien corps presque au repos : la nouvelle pièce prend sa place.
        assert_eq!((s.corps.nombre_eveilles(), s.corps.nombre_endormis()), (2, 1));
        assert!(s.endormie(ids[0]).is_some(), "le plus ancien dort");
        assert_eq!(s.etat_piece(ids[1]), EtatMorceau::Libre);
        assert_eq!(s.etat_piece(ids[2]), EtatMorceau::Libre);
        let compteurs = s.corps.compteurs();
        assert_eq!((compteurs.endormis_par_budget, compteurs.figes_en_l_air), (1, 0));
        // Aucune pièce perdue : trois pièces, trois corps, et la pièce endormie est un obstacle.
        assert_eq!(s.corps.len(), 3);
        assert_eq!(s.plans_de_la_piece(ids[0]).len(), 1);
        assert!((-0.02..=0.02).contains(&bas_m(&s.corps.boite(ids[0], PIECE).unwrap())));
        for _ in 0..200 {
            s.pas(false);
        }
        assert_eq!((s.corps.nombre_eveilles(), s.corps.nombre_endormis()), (0, 3));
        assert!(ids.iter().all(|id| s.endormie(*id).is_some()));
        assert_eq!(s.corps.compteurs().endormis_par_budget, 1);
    }

    #[test]
    fn budget_a_2_trois_corps_en_chute_aucun_fige_en_l_air() {
        // Trois pièces naissent à 30 m du sol au même pas : aucune n'a d'appui.
        let (mut s, ids) = scene_budget(2, 30.0, 3);
        for id in &ids {
            s.casser(*id, Vec3::ZERO);
        }
        let mut pas_du_premier_appui = None;
        for pas in 0..500 {
            s.pas(false);
            let en_l_air = ids
                .iter()
                .all(|id| bas_m(&s.corps.boite(*id, PIECE).unwrap()) > 0.5);
            if en_l_air {
                // Le budget déborde (3 pour 2, sous la borne dure de 4) : rien n'est figé en l'air.
                assert_eq!(
                    (s.corps.nombre_eveilles(), s.corps.nombre_endormis()),
                    (3, 0),
                    "pas {pas}"
                );
            } else if pas_du_premier_appui.is_none() {
                pas_du_premier_appui = Some(pas);
            }
            for id in &ids {
                let pose_au_sol = bas_m(&s.corps.boite(*id, PIECE).unwrap()) < 0.05;
                assert!(
                    s.endormie(*id).is_none() || pose_au_sol,
                    "pièce endormie en l'air au pas {pas}"
                );
            }
        }
        let compteurs = s.corps.compteurs();
        println!("chute de 30 m : premier appui au pas {pas_du_premier_appui:?}, compteurs {compteurs:?}");
        assert!(
            pas_du_premier_appui.is_some_and(|p| p > 60),
            "la chute dure plus de 2 s"
        );
        assert_eq!(compteurs.figes_en_l_air, 0);
        assert!(
            compteurs.endormis_par_budget >= 1,
            "au sol, le budget endort un corps qui a un appui"
        );
        assert_eq!((s.corps.nombre_eveilles(), s.corps.nombre_endormis()), (0, 3));
    }

    #[test]
    fn budget_un_corps_qui_pivote_n_est_pas_endormi() {
        // Budget à 1. Le mât A, heurté au pied, pivote sur un coin puis sur une arête pendant sa chute.
        let (mut s, ids) = scene_budget(1, 0.0, 1);
        let a = ids[0];
        s.casser(a, Vec3::new(0.0, 0.0, -9.0));
        let hauteur = |s: &Scene, id: Id| s.corps.boite(id, PIECE).unwrap().centre[1];
        let mut pas = 0;
        while hauteur(&s, a) > 3.0 {
            s.pas(false);
            pas += 1;
            assert!(pas < 120, "le mât doit tomber");
        }
        let pivot = &s.corps.eveilles[&(a, PIECE)];
        println!(
            "pivot au pas {pas} : {} coin(s) en appui, centre à {:.3} m, vitesse {:?}, rotation {:?}",
            pivot.coins_en_appui, pivot.centre[1], pivot.vitesse, pivot.vitesse_angulaire
        );
        assert!(
            pivot.appui && pivot.coins_en_appui < COINS_REPOS && !pivot.lent(),
            "le mât pivote"
        );
        // Une seconde pièce naît à 30 m du sol : 2 corps pour un budget de 1, aucun n'est presque au repos.
        let b = Id(0x5100);
        s.ajouter(b, def_lampadaire(), [20.0, 30.0, -30.0]);
        s.casser(b, Vec3::ZERO);
        let mut penche = 0;
        while s.corps.compteurs().endormis_par_budget == 0 {
            s.pas(false);
            pas += 1;
            assert!(pas < 300, "le budget doit endormir le mât couché");
            if hauteur(&s, a) > 0.5 {
                // Le mât est encore penché : le budget déborde (2 pour 1, borne dure de 2), rien n'est figé.
                penche += 1;
                assert_eq!(
                    (s.corps.nombre_eveilles(), s.corps.nombre_endormis()),
                    (2, 0),
                    "pas {pas}"
                );
            }
        }
        // Le mât est endormi couché, pas penché ; la pièce en l'air tombe encore.
        println!("mât resté penché {penche} pas avec le budget dépassé, endormi couché au pas {pas}");
        assert!(
            penche > 5,
            "le mât est resté penché {penche} pas avec le budget dépassé"
        );
        assert!(s.endormie(a).is_some());
        assert!(hauteur(&s, a) < 0.2, "mât endormi à {} m", hauteur(&s, a));
        assert_eq!(s.etat_piece(b), EtatMorceau::Libre);
        assert_eq!(s.corps.compteurs().figes_en_l_air, 0);
    }

    #[test]
    fn borne_dure_du_budget_le_plus_ancien_est_endormi_et_compte() {
        // Cinq pièces en l'air pour un budget de 2 : la borne dure (4) est dépassée d'un corps.
        let (mut s, ids) = scene_budget(2, 30.0, 5);
        for id in &ids {
            s.casser(*id, Vec3::ZERO);
        }
        s.pas(false);
        assert_eq!((s.corps.nombre_eveilles(), s.corps.nombre_endormis()), (4, 1));
        let compteurs = s.corps.compteurs();
        assert_eq!((compteurs.figes_en_l_air, compteurs.endormis_par_budget), (1, 0));
        assert!(
            s.endormie(ids[0]).is_some(),
            "à égalité d'ancienneté : l'ordre des identifiants"
        );
        assert_eq!(s.corps.len(), 5, "aucune pièce perdue");
    }

    #[test]
    fn corps_tombe_sous_le_monde_pose_a_sa_pose_de_naissance() {
        let mut s = Scene::nouvelle(vehicule_en(Vec3::ZERO, 0.0));
        s.decor = Box::new(SansSol);
        s.corps.reglages.plancher_m = -5.0;
        s.ajouter(LAMPE, def_lampadaire(), [3.0, 0.0, -20.0]);
        s.casser(LAMPE, Vec3::new(0.0, 0.0, -2.0));
        let mut pas = 0;
        while s.endormie(LAMPE).is_none() {
            s.pas(false);
            pas += 1;
            assert!(pas < 200, "le corps perdu doit être posé");
        }
        let pose = s.endormie(LAMPE).unwrap();
        let compteurs = s.corps.compteurs();
        println!("sous le monde : posé au pas {pas}, pose {pose:?}, compteurs {compteurs:?}");
        assert_eq!(compteurs.perdus_sous_le_monde, 1);
        assert_eq!(
            (
                compteurs.perdus_non_finis,
                compteurs.perdus_sans_appui,
                compteurs.poses_forcees
            ),
            (0, 0, 0)
        );
        // Pose de naissance : celle de l'objet.
        for (x, attendu) in pose.position.iter().zip([3.0, 0.0, -20.0]) {
            assert!((x - attendu).abs() < 1e-9, "pose {:?}", pose.position);
        }
        assert_eq!(pose.rotation, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(s.essais_de_place, 1, "place libre au premier essai");
    }

    #[test]
    fn corps_perdu_place_occupee_essais_pendant_2_s_puis_pose() {
        let mut s = Scene::nouvelle(vehicule_en(Vec3::ZERO, 0.0));
        s.decor = Box::new(SansSol);
        s.corps.reglages.plancher_m = -5.0;
        s.place_libre = false;
        s.ajouter(LAMPE, def_lampadaire(), [3.0, 0.0, -20.0]);
        s.casser(LAMPE, Vec3::ZERO);
        let mut pas = 0;
        while s.endormie(LAMPE).is_none() {
            s.pas(false);
            pas += 1;
            assert!(pas < 300, "le corps perdu doit être posé");
        }
        let compteurs = s.corps.compteurs();
        println!(
            "place occupée : posé au pas {pas}, {} essais, compteurs {compteurs:?}",
            s.essais_de_place
        );
        assert_eq!((compteurs.perdus_sous_le_monde, compteurs.poses_forcees), (1, 1));
        // Un essai par pas pendant 2 s (60 pas), le corps reste libre dans la table ; puis il est posé.
        assert!(
            (60..=62).contains(&s.essais_de_place),
            "{} essais",
            s.essais_de_place
        );
        assert_eq!(s.corps.len(), 1, "aucune pièce perdue");
    }

    #[test]
    fn corps_non_fini_pose_a_sa_derniere_pose_avec_appui() {
        let mut s = Scene::nouvelle(vehicule_en(Vec3::ZERO, 0.0));
        s.ajouter(LAMPE, def_borne(), [3.0, 0.0, -20.0]);
        s.casser(LAMPE, Vec3::ZERO);
        for _ in 0..30 {
            s.pas(false);
        }
        let sure = s.corps.pose(LAMPE, PIECE).unwrap();
        s.corps.eveilles.get_mut(&(LAMPE, PIECE)).unwrap().vitesse[0] = f64::NAN;
        s.pas(false);
        let pose = s
            .endormie(LAMPE)
            .expect("corps non fini : posé au même pas, place libre");
        assert_eq!(s.corps.compteurs().perdus_non_finis, 1);
        for (x, attendu) in pose.position.iter().zip(sure.position) {
            assert!(
                (x - attendu).abs() < 1e-3,
                "pose {:?}, dernière pose avec appui {:?}",
                pose.position,
                sure.position
            );
        }
        assert!((-0.02..=0.02).contains(&bas_m(&s.corps.boite(LAMPE, PIECE).unwrap())));
    }

    #[test]
    fn corps_sans_appui_pendant_20_s_perdu() {
        let mut s = Scene::nouvelle(vehicule_en(Vec3::ZERO, 0.0));
        s.decor = Box::new(SansSol);
        s.corps.reglages.plancher_m = -1.0e9;
        s.ajouter(LAMPE, def_lampadaire(), [3.0, 0.0, -20.0]);
        s.casser(LAMPE, Vec3::ZERO);
        for _ in 0..599 {
            s.pas(false);
        }
        assert_eq!(
            s.etat_piece(LAMPE),
            EtatMorceau::Libre,
            "19,97 s sans appui : encore en chute"
        );
        assert_eq!(s.corps.compteurs(), CompteursCorps::default());
        for _ in 0..3 {
            s.pas(false);
        }
        assert_eq!(s.corps.compteurs().perdus_sans_appui, 1);
        assert!(s.endormie(LAMPE).is_some());
    }

    #[test]
    fn un_morceau_ne_traverse_pas_un_mur() {
        let mut s = Scene::nouvelle(vehicule_en(Vec3::ZERO, 0.0));
        // Mur de 10 × 4 × 1 m ; sa face est à z = −24, à 3,7 m de la borne.
        s.decor = Box::new(SolAvecBoites {
            boites: vec![Boite {
                centre: Vec3::new(0.0, 2.0, -24.5),
                rotation: Quat::IDENTITY,
                demi: Vec3::new(5.0, 2.0, 0.5),
            }],
            ..SolAvecBoites::default()
        });
        s.ajouter(LAMPE, def_borne(), [0.0, 0.0, -20.0]);
        s.casser(LAMPE, Vec3::new(0.0, 0.0, -15.0));
        let mut z_min = f64::MAX;
        for _ in 0..400 {
            s.pas(false);
            let b = s.corps.boite(LAMPE, PIECE).unwrap();
            z_min = z_min.min(b.centre[2]);
        }
        println!("mur : plus petit z du centre de la pièce {z_min:.3} m (face du mur à −24 m)");
        assert!(z_min < -23.0, "la pièce va jusqu'au mur : z = {z_min}");
        assert!(
            z_min > -24.0,
            "le centre de la pièce ne passe pas la face du mur : z = {z_min}"
        );
        assert!(s.endormie(LAMPE).is_some(), "la pièce s'endort");
    }

    #[test]
    fn reprise_depuis_la_table_meme_obstacle_et_menage_apres_la_remise() {
        let mut s = Scene::nouvelle(vehicule_en(Vec3::ZERO, 0.0));
        s.ajouter(LAMPE, def_borne(), [0.0, 0.0, -20.0]);
        s.casser(LAMPE, Vec3::new(1.0, 0.0, -3.0));
        for _ in 0..300 {
            s.pas(false);
        }
        assert!(s.endormie(LAMPE).is_some());
        let cle = (LAMPE, PIECE);
        let avant = s.corps.endormis[&cle].boite;
        assert_eq!(s.plans_de_la_piece(LAMPE).len(), 1);

        // Chunk déchargé puis rechargé : le corps se reconstruit depuis (pose, définition, échelle).
        assert_eq!(s.corps.retirer_objet(LAMPE), 1);
        assert!(s.corps.is_empty());
        assert_eq!(s.corps.reprendre_objet(LAMPE, &s.obstacles, &s.table), 1);
        assert_eq!(s.corps.endormis[&cle].boite, avant, "même boîte au bit près");
        assert_eq!(s.plans_de_la_piece(LAMPE).len(), 1);

        // Remise de l'objet : la pièce n'agit plus à la lecture suivante, puis le ménage retire son corps.
        s.table.remettre(LAMPE, s.tick, |_, _| true).unwrap();
        {
            let sol = s.obstacles.sol(&*s.decor, &s.table).avec_corps(&s.corps);
            assert!(sol.impulsion_max_ns(identifiant_plan(LAMPE, PIECE)).is_infinite());
        }
        s.pas(false);
        assert!(s.corps.is_empty());
        assert!(s.corps.plans.is_empty() && s.corps.cases.is_empty());
    }

    #[test]
    fn dix_mille_objets_intacts_zero_corps_zero_ligne() {
        let mut s = Scene::nouvelle(vehicule_en(Vec3::ZERO, 0.0));
        let definition = def_lampadaire();
        for i in 0..10_000_u64 {
            let position = [10.0 * (i % 100) as f64, 0.0, -10.0 * (i / 100) as f64 - 50.0];
            s.ajouter(Id(0x9000_0000 + i), definition.clone(), position);
        }
        let debut = Instant::now();
        for _ in 0..30 {
            assert!(s.pas(true).is_empty());
        }
        println!(
            "10 000 objets intacts, 30 pas (voiture comprise) : {:?}",
            debut.elapsed()
        );
        assert_eq!(s.obstacles.len(), 10_000);
        assert!(s.corps.is_empty());
        assert!(s.table.is_empty());
    }

    #[test]
    fn identifiant_de_plan_melange_splitmix64() {
        // Première sortie de SplitMix64 pour la graine 0.
        assert_eq!(identifiant_plan(Id(0), 0), 0xE220_A839_7B1D_CDAF);
        let mut vus = std::collections::BTreeSet::new();
        for id in [0, 1, 2, u64::MAX, LAMPE.0] {
            for numero in [0, 1, 2, 32, u8::MAX] {
                assert!(vus.insert(identifiant_plan(Id(id), numero)), "{id} {numero}");
            }
        }
    }
}

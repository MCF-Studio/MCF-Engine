//! Physique d'un véhicule : corps rigide à 6 degrés de liberté, roues par lancer de rayon avec suspension
//! (ressort, amortisseur, butée, antiroulis), pneus ([`crate::pneu`]), transmission ([`crate::transmission`]),
//! freins, aides à la conduite. Sans ECS : [`avancer_monde`] (tous les véhicules ensemble, contacts entre
//! caisses) est appelé par le plugin (serveur ou client) ; [`Vehicule::avancer`] (un véhicule seul) par les tests.
//!
//! Intégration par **sous-pas** d'au plus [`SOUS_PAS_S`] : un pneu est un ressort raide.
//! La rotation des roues et l'embrayage sont résolus de façon **implicite** (raideur locale du pneu, embrayage
//! collé = lien rigide sans instabilité), le reste en Euler semi-implicite.
//!
//! Repère du véhicule : Y en haut, avant = −Z, droite = +X.

use std::sync::Arc;

use bevy::math::{Mat3, Quat, Vec3, ops};
use serde::{Deserialize, Serialize};

use crate::fiche::Fiche;
use crate::pneu::{CourbePneu, VITESSE_TENUE_FIN, effort_tenu, reduction_combinee};
use crate::sol::{Boite, PlanDecor, Sol, plan_boite_contre_boite};
use crate::transmission::{ModeBoite, TR_MIN, Transmission};

/// Durée maximale d'un sous-pas (s).
pub const SOUS_PAS_S: f32 = 1.0 / 500.0;
/// Pesanteur (m/s²).
pub const G: f32 = 9.81;
/// Masse volumique de l'air (kg/m³).
const RHO_AIR: f32 = 1.2;
/// Glissement (rad/s) de l'embrayage sous lequel il transmet comme collé.
const EMBRAYAGE_COLLE_RAD_S: f32 = 0.1;
/// Raideur (N/m) des butées de suspension et des contacts de la caisse avec le sol.
const RAIDEUR_BUTEE: f32 = 400_000.0;
/// Amortissement relatif (1 = critique) des butées et des contacts de la caisse, calculé pour un quart de la masse.
/// Avant le 2026-12-05 : 4 000 N·s/m pour la caisse (≈ 0,18) et rien pour la butée, d'où des rebonds de 60 à 80 %
/// de la vitesse d'impact (retour d'Aroun : « on rebondit dans tous les sens »).
const AMORTI_CHOC: f32 = 1.0;
/// Hauteur au-dessus d'un coin de caisse d'où part le lancer qui cherche le sol (m). Un obstacle plus haut que
/// le coin de plus de cette valeur est un mur, pas un sol : il ne doit pas soulever la caisse (avant : 1 m, une
/// bordure ou un muret enfonçait le coin d'un mètre et lançait la caisse en l'air).
const SONDE_COIN_M: f32 = 0.5;
/// Vitesse maximale admise (m/s) et vitesse angulaire maximale (rad/s) : au-delà, quelque chose a divergé.
const VITESSE_MAX: f32 = 150.0;
const ROTATION_MAX: f32 = 40.0;

// Contacts de la caisse avec le décor solide (spec : `mcf/docs/vehicule-collisions.md`).
/// Marge ajoutée à la boîte de la caisse pour la requête du décor, en plus du trajet du pas (m).
const MARGE_DECOR_M: f32 = 0.05;
/// Plans du décor gardés par pas fixe ; au-delà : ignorés et comptés.
const PLANS_MAX: usize = 16;
/// Chocs d'obstacles cassables gardés par véhicule et par pas fixe, dans chacune des deux listes : obstacles qui
/// ont cédé (`Vehicule::decor_cede`), obstacles touchés sans céder (`Vehicule::decor_touche`).
const DECOR_CHOCS_MAX: usize = 8;
/// Points de contact gardés par plan (les coins les plus enfoncés).
const POINTS_PAR_PLAN: usize = 4;
/// Un coin plus enfoncé que cette valeur derrière un plan est à côté de l'obstacle, pas dedans (m).
const ENFONCEMENT_MAX_M: f32 = 1.0;
/// Un plan dont le point est plus loin que cette valeur au-delà de la boîte est refusé (carte non fiable, m).
const PLAN_LOIN_M: f32 = 10.0;
/// Restitution d'un choc contre le décor ; nulle sous [`VITESSE_REBOND_MIN`].
const RESTITUTION: f32 = 0.1;
const VITESSE_REBOND_MIN: f32 = 1.0;
/// Frottement de la caisse sur un obstacle, multiplié par l'adhérence du plan (même valeur que contre le sol).
const FROTTEMENT_CAISSE: f32 = 0.6;
/// Itérations de la résolution des impulsions, dans un ordre fixe.
const ITERATIONS_CONTACT: usize = 4;
/// Sortie de l'enfoncement : tolérance (m), part corrigée par sous-pas, vitesse maximale de sortie (m/s).
const TOLERANCE_ENFONCEMENT_M: f32 = 0.01;
const PART_SORTIE: f32 = 0.2;
const SORTIE_MAX_M_S: f32 = 2.0;
/// Contact entre deux caisses : un coin d'une boîte compte s'il est dans l'autre boîte agrandie de cette marge
/// (m), plus le trajet du sous-pas (deux caisses de même largeur, l'une derrière l'autre : coins sur le bord).
const MARGE_COIN_M: f32 = 0.02;

/// Entrées du conducteur, bornées par [`Commandes::bornees`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Commandes {
    /// Accélérateur, [0, 1].
    pub accelerateur: f32,
    /// Frein, [0, 1].
    pub frein: f32,
    /// Direction, [−1, 1] : −1 à gauche, 1 à droite.
    pub direction: f32,
    /// Frein à main, [0, 1].
    pub frein_a_main: f32,
    /// Pédale d'embrayage, [0, 1] (boîte manuelle sans embrayage automatique).
    pub embrayage: f32,
    /// Rapport demandé en boîte manuelle (−1 marche arrière, 0 point mort, 1..) ; `None` : inchangé.
    pub rapport: Option<i32>,
}

impl Commandes {
    /// Commandes ramenées dans leurs bornes ; une valeur non finie devient 0 (entrée réseau non fiable).
    pub fn bornees(self) -> Self {
        let b = |x: f32, min: f32| if x.is_finite() { x.clamp(min, 1.0) } else { 0.0 };
        Self {
            accelerateur: b(self.accelerateur, 0.0),
            frein: b(self.frein, 0.0),
            direction: b(self.direction, -1.0),
            frein_a_main: b(self.frein_a_main, 0.0),
            embrayage: b(self.embrayage, 0.0),
            rapport: self.rapport.map(|r| r.clamp(-1, 64)),
        }
    }
}

/// Aides à la conduite, réglables d'arcade à simulation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Aides {
    /// Antiblocage des roues au freinage.
    pub abs: bool,
    /// Antipatinage à l'accélération.
    pub antipatinage: bool,
    /// Direction moins vive à haute vitesse, [0, 1] (0 = braquage plein à toute vitesse).
    pub direction_progressive: f32,
    /// Maintien à l'arrêt : sans pédale, le véhicule arrêté ne roule pas tout seul.
    pub maintien_arret: bool,
}

impl Default for Aides {
    fn default() -> Self {
        Self {
            abs: true,
            antipatinage: true,
            direction_progressive: 0.6,
            maintien_arret: true,
        }
    }
}

/// Préférences du **joueur** (pas du véhicule) : boîte, embrayage, aides.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Preferences {
    /// Boîte automatique ou manuelle.
    pub boite: ModeBoite,
    /// Embrayage automatique (en boîte manuelle, sinon toujours automatique).
    pub embrayage_auto: bool,
    /// Aides à la conduite.
    pub aides: Aides,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            boite: ModeBoite::Auto,
            embrayage_auto: true,
            aides: Aides::default(),
        }
    }
}

/// État d'une roue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Roue {
    /// Essieu de la roue (index dans la fiche).
    pub essieu: usize,
    /// Côté : −1 gauche, 0 roue unique, 1 droite.
    pub cote: f32,
    /// Centre de roue suspension détendue, repère du véhicule (m).
    pub attache: Vec3,
    /// Vitesse de rotation (rad/s, positive en marche avant).
    pub omega: f32,
    /// Angle de rotation cumulé (rad), pour le rendu.
    pub angle: f32,
    /// Braquage (rad, positif vers la droite).
    pub braquage: f32,
    /// Compression de la suspension (m, 0 = détendue).
    pub compression: f32,
    /// La roue touche le sol.
    pub contact: bool,
    /// Charge sur la roue (N).
    pub charge: f32,
    /// Glissement normalisé du pneu (1 = pic) : fumée, crissement.
    pub glissement: f32,
}

/// Écart toléré sur la longueur de la rotation d'un [`EtatDynamique`] (quaternion unitaire).
const TOLERANCE_ROTATION: f32 = 1e-3;

/// Ce qui change pendant la simulation pour une roue (le reste, attache, essieu, côté, vient de la fiche).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EtatRoue {
    /// Vitesse de rotation (rad/s).
    pub omega: f32,
    /// Angle de rotation cumulé (rad).
    pub angle: f32,
    /// Braquage (rad).
    pub braquage: f32,
    /// Compression de la suspension (m).
    pub compression: f32,
    /// La roue touche le sol.
    pub contact: bool,
    /// Charge sur la roue (N).
    pub charge: f32,
    /// Glissement normalisé du pneu.
    pub glissement: f32,
}

impl EtatRoue {
    fn de(r: &Roue) -> Self {
        Self {
            omega: r.omega,
            angle: r.angle,
            braquage: r.braquage,
            compression: r.compression,
            contact: r.contact,
            charge: r.charge,
            glissement: r.glissement,
        }
    }

    fn est_valide(&self) -> bool {
        [
            self.omega,
            self.angle,
            self.braquage,
            self.compression,
            self.charge,
            self.glissement,
        ]
        .iter()
        .all(|v| v.is_finite())
    }

    fn appliquer(&self, r: &mut Roue) {
        r.omega = self.omega;
        r.angle = self.angle;
        r.braquage = self.braquage;
        r.compression = self.compression;
        r.contact = self.contact;
        r.charge = self.charge;
        r.glissement = self.glissement;
    }
}

/// Instantané complet de l'état dynamique d'un [`Vehicule`] ([`Vehicule::etat_dynamique`],
/// [`Vehicule::restaurer`]). Il ne contient pas la fiche : le véhicule qui le reçoit doit avoir la même.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EtatDynamique {
    /// Centre de gravité (monde).
    pub centre: Vec3,
    /// Orientation (unitaire).
    pub rotation: Quat,
    /// Vitesse du centre de gravité (m/s).
    pub vitesse: Vec3,
    /// Vitesse angulaire (rad/s, monde).
    pub vitesse_angulaire: Vec3,
    /// Une entrée par roue, dans l'ordre de [`Vehicule::roues`].
    pub roues: Vec<EtatRoue>,
    /// Transmission complète, états internes compris (attente du changement de sens, délai entre passages).
    pub transmission: Transmission,
    /// Facteur de gaz de l'antipatinage, [0, 1].
    pub antipatinage: f32,
}

/// Pourquoi [`Vehicule::restaurer`] refuse un état.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum EtatInvalide {
    #[error("état de {recu} roues pour un véhicule de {attendu} roues")]
    /// Le nombre de roues de l'état diffère de celui du véhicule (autre fiche).
    NombreDeRoues {
        /// Roues du véhicule.
        attendu: usize,
        /// Roues de l'état reçu.
        recu: usize,
    },
    /// Valeur non finie ou hors de son domaine (nom du champ).
    #[error("valeur non valide : {0}")]
    NonFini(&'static str),
    /// Rapport hors de la boîte, durée négative ou régime non fini.
    #[error("transmission hors des rapports de la boîte ou valeur non finie")]
    Transmission,
}

/// Ce que la caisse a heurté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AutreChoc {
    /// Obstacle du décor solide : [`PlanDecor::id`].
    Decor(u64),
    /// Autre véhicule : son [`EntreeVehicule::id`].
    Vehicule(u64),
}

/// Choc le plus fort d'un pas fixe pour un véhicule (sons, dégâts, vibration de la manette). Les impulsions d'un
/// même obstacle sont additionnées sur tout le pas fixe (tous les points, tous les sous-pas) ; le choc gardé est
/// l'obstacle de plus grande somme. Un véhicule posé contre un mur donne aussi un choc, faible : au jeu de choisir
/// son seuil (ordre de grandeur : masse × variation de vitesse, 1 500 kg à 15 m/s contre un mur ≈ 20 000 N·s).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChocVehicule {
    /// Point du choc (monde) : moyenne des points de contact, pondérée par leur impulsion.
    pub point: Vec3,
    /// Normale unitaire, de l'obstacle vers le véhicule.
    pub normale: Vec3,
    /// Somme des impulsions normales reçues de cet obstacle pendant le pas fixe (N·s).
    pub impulsion_ns: f32,
    /// Obstacle heurté.
    pub autre: AutreChoc,
}

/// Un véhicule simulé.
#[derive(Debug, Clone)]
pub struct Vehicule {
    /// Réglages du modèle.
    pub fiche: Arc<Fiche>,
    courbe: CourbePneu,
    inertie: Vec3,
    /// Centre de gravité (monde).
    pub centre: Vec3,
    /// Orientation.
    pub rotation: Quat,
    /// Vitesse du centre de gravité (m/s).
    pub vitesse: Vec3,
    /// Vitesse angulaire (rad/s, monde).
    pub vitesse_angulaire: Vec3,
    /// Roues.
    pub roues: Vec<Roue>,
    /// Transmission.
    pub transmission: Transmission,
    /// Facteur de gaz de l'antipatinage, [0, 1].
    antipatinage: f32,
    /// Empattement de référence des essieux directeurs (m) : distance au milieu des essieux non directeurs.
    reference_z: f32,
    /// Un incident (valeur non finie, divergence) a remis le véhicule au repos : compteur, pour le journal.
    pub incidents: u32,
    /// Plans du décor refusés (valeur non finie, normale non unitaire, trop loin) ou au-delà de [`PLANS_MAX`] :
    /// compteur, pour le journal.
    pub plans_ignores: u32,
    /// Choc le plus fort du dernier pas fixe ([`ChocVehicule`]), `None` sans contact. Sortie seulement : il ne
    /// fait pas partie de [`EtatDynamique`].
    pub choc: Option<ChocVehicule>,
    /// Obstacles cassables du décor qui ont cédé sous ce véhicule pendant le dernier pas fixe
    /// ([`Sol::impulsion_max_ns`]), dans l'ordre de leur premier contact. L'impulsion de chaque choc vaut au moins
    /// le maximum de l'obstacle. Sortie seulement, comme `choc`. Tampon réutilisé : vidé à chaque pas fixe, au plus
    /// [`DECOR_CHOCS_MAX`] chocs.
    pub decor_cede: Vec<ChocVehicule>,
    /// Obstacles qui ont cédé au-delà de [`DECOR_CHOCS_MAX`] pendant un pas fixe : compteur, pour le journal. Leur
    /// choc n'est pas donné. L'obstacle, resté en place, cède de nouveau au pas suivant.
    pub decor_cede_ignores: u32,
    /// Obstacles cassables du décor (maximum d'impulsion fini, [`Sol::impulsion_max_vehicule_ns`]) que ce véhicule
    /// a touchés pendant le dernier pas fixe **sans** les faire céder, dans l'ordre de leur premier contact.
    /// L'impulsion de chaque choc est la somme reçue de l'obstacle pendant le pas : moins que son maximum. `choc`
    /// garde seulement le choc le plus fort du pas ; cette liste donne les autres au décor qui suit un choc sur
    /// plusieurs pas (épisode de choc, `mcf/docs/destruction.md`, § 4.2). Un obstacle est dans `decor_cede` ou
    /// dans cette liste, jamais dans les deux. Sortie seulement, comme `choc`. Tampon réutilisé : vidé à chaque
    /// pas fixe, au plus [`DECOR_CHOCS_MAX`] chocs.
    pub decor_touche: Vec<ChocVehicule>,
    /// Obstacles touchés sans céder au-delà de [`DECOR_CHOCS_MAX`] pendant un pas fixe : compteur, pour le journal.
    /// Leur choc n'est pas donné.
    pub decor_touche_ignores: u32,
    /// Plans du décor du pas fixe en cours (tampon réutilisé, pas un état du véhicule).
    plans: Vec<PlanDecor>,
    /// Impulsion maximale de l'obstacle de chaque plan de `plans` (même indice).
    plans_max: Vec<f32>,
    /// Budgets des obstacles cassables du pas fixe en cours, pour tous les véhicules d'un appel de
    /// [`avancer_monde`]. Tampon réutilisé (vidé, pas recréé), pas un état du véhicule : le premier véhicule de la
    /// liste triée le prête au pas fixe. Le tampon suit ce véhicule : une allocation quand la tête de la liste
    /// triée change, pas une par pas.
    budgets: Vec<BudgetDecor>,
}

impl Vehicule {
    /// Véhicule posé au repos, origine de son repère en `origine` (au sol), orienté par `rotation`.
    pub fn nouveau(fiche: Arc<Fiche>, origine: Vec3, rotation: Quat) -> Self {
        let courbe = CourbePneu::nouvelle(&fiche.pneu);
        let inertie = Vec3::from(fiche.inertie());
        let mut roues = Vec::new();
        for (i, e) in fiche.essieux.iter().enumerate() {
            let cotes: &[f32] = if e.voie_m > 0.0 { &[-1.0, 1.0] } else { &[0.0] };
            for &cote in cotes {
                roues.push(Roue {
                    essieu: i,
                    cote,
                    attache: Vec3::new(cote * e.voie_m * 0.5, e.hauteur_m, e.z_m),
                    omega: 0.0,
                    angle: 0.0,
                    braquage: 0.0,
                    compression: 0.0,
                    contact: false,
                    charge: 0.0,
                    glissement: 0.0,
                });
            }
        }
        let fixes: Vec<f32> = fiche
            .essieux
            .iter()
            .filter(|e| e.braquage_max_deg <= 0.0)
            .map(|e| e.z_m)
            .collect();
        let reference_z = if fixes.is_empty() {
            fiche.essieux.last().map_or(0.0, |e| e.z_m)
        } else {
            fixes.iter().sum::<f32>() / fixes.len() as f32
        };
        let transmission = Transmission::nouvelle(&fiche.moteur);
        let centre = origine + rotation * Vec3::from(fiche.centre_gravite_m);
        Self {
            fiche,
            courbe,
            inertie,
            centre,
            rotation,
            vitesse: Vec3::ZERO,
            vitesse_angulaire: Vec3::ZERO,
            roues,
            transmission,
            antipatinage: 1.0,
            reference_z,
            incidents: 0,
            plans_ignores: 0,
            choc: None,
            decor_cede: Vec::with_capacity(DECOR_CHOCS_MAX),
            decor_cede_ignores: 0,
            decor_touche: Vec::with_capacity(DECOR_CHOCS_MAX),
            decor_touche_ignores: 0,
            plans: Vec::new(),
            plans_max: Vec::new(),
            budgets: Vec::new(),
        }
    }

    /// Change à chaud la répartition du couple entre les essieux (traction, propulsion, 4 roues motrices) : part
    /// de chaque essieu, 0 = non moteur. La fiche modifiée est validée comme une fiche ; l'état (vitesse, rapport,
    /// régime) est conservé.
    pub fn regler_transmission(&mut self, parts: &[f32]) -> Result<(), crate::fiche::ErreurFiche> {
        let mut fiche = (*self.fiche).clone();
        if parts.len() != fiche.essieux.len() {
            return Err(crate::fiche::ErreurFiche::Invalide {
                champ: "essieux[].part_couple".into(),
                raison: format!("{} parts pour {} essieux", parts.len(), fiche.essieux.len()),
            });
        }
        for (e, p) in fiche.essieux.iter_mut().zip(parts) {
            e.moteur = *p > 0.0;
            e.part_couple = (*p > 0.0).then_some(*p);
        }
        fiche.valider()?;
        self.fiche = Arc::new(fiche);
        Ok(())
    }

    /// Origine du repère du véhicule (monde) : ce que suit le `Transform` du modèle.
    pub fn origine(&self) -> Vec3 {
        self.centre - self.rotation * Vec3::from(self.fiche.centre_gravite_m)
    }

    /// Vers l'avant du véhicule (monde).
    pub fn avant(&self) -> Vec3 {
        self.rotation * Vec3::NEG_Z
    }

    /// Vitesse vers l'avant (m/s, négative en marche arrière).
    pub fn vitesse_avant(&self) -> f32 {
        self.vitesse.dot(self.avant())
    }

    /// Instantané complet de l'état qui change pendant la simulation (pour la réconciliation réseau : le client
    /// remet l'état du serveur, puis rejoue ses entrées). `restaurer(etat_dynamique())` puis `avancer` donne le
    /// même résultat, au bit près, que le véhicule d'origine.
    pub fn etat_dynamique(&self) -> EtatDynamique {
        EtatDynamique {
            centre: self.centre,
            rotation: self.rotation,
            vitesse: self.vitesse,
            vitesse_angulaire: self.vitesse_angulaire,
            roues: self.roues.iter().map(EtatRoue::de).collect(),
            transmission: self.transmission.clone(),
            antipatinage: self.antipatinage,
        }
    }

    /// Remet un état pris par [`Vehicule::etat_dynamique`] sur un véhicule de la même fiche. L'état peut venir du
    /// réseau : il est validé en entier (nombre de roues, valeurs finies, rotation unitaire, rapports de la boîte)
    /// avant toute écriture. Refusé = véhicule inchangé.
    pub fn restaurer(&mut self, etat: &EtatDynamique) -> Result<(), EtatInvalide> {
        if etat.roues.len() != self.roues.len() {
            return Err(EtatInvalide::NombreDeRoues {
                attendu: self.roues.len(),
                recu: etat.roues.len(),
            });
        }
        let vecteurs_finis =
            etat.centre.is_finite() && etat.vitesse.is_finite() && etat.vitesse_angulaire.is_finite();
        if !vecteurs_finis {
            return Err(EtatInvalide::NonFini("centre, vitesse ou vitesse angulaire"));
        }
        if !(etat.rotation.is_finite() && (etat.rotation.length() - 1.0).abs() <= TOLERANCE_ROTATION) {
            return Err(EtatInvalide::NonFini("rotation (finie et unitaire)"));
        }
        if !etat.roues.iter().all(EtatRoue::est_valide) {
            return Err(EtatInvalide::NonFini("roue"));
        }
        if !(etat.antipatinage.is_finite() && (0.0..=1.0).contains(&etat.antipatinage)) {
            return Err(EtatInvalide::NonFini("antipatinage (dans [0, 1])"));
        }
        if !etat.transmission.est_valide(&self.fiche.boite) {
            return Err(EtatInvalide::Transmission);
        }
        self.centre = etat.centre;
        self.rotation = etat.rotation;
        self.vitesse = etat.vitesse;
        self.vitesse_angulaire = etat.vitesse_angulaire;
        for (roue, e) in self.roues.iter_mut().zip(&etat.roues) {
            e.appliquer(roue);
        }
        self.transmission = etat.transmission.clone();
        self.antipatinage = etat.antipatinage;
        Ok(())
    }

    /// Centre de la roue `i` dans le repère du véhicule (suspension comprise), pour le rendu.
    pub fn centre_roue(&self, i: usize) -> Vec3 {
        let r = &self.roues[i];
        r.attache + Vec3::Y * r.compression
    }

    /// Avance ce véhicule seul de `dt` secondes (découpé en sous-pas), décor solide compris. Même code que
    /// [`avancer_monde`] avec un seul véhicule : sans contact avec un autre véhicule.
    pub fn avancer(&mut self, dt: f32, commandes: Commandes, preferences: &Preferences, sol: &dyn Sol) {
        let mut seul = [EntreeVehicule {
            id: 0,
            vehicule: self,
            commandes,
            preferences,
        }];
        avancer_monde(dt, &mut seul, sol);
    }

    /// Prépare le pas fixe : commandes bornées, rapport demandé en boîte manuelle, plans du décor. `id` :
    /// identifiant du véhicule ([`EntreeVehicule::id`]), donné au décor.
    fn preparer(
        &mut self,
        id: u64,
        dt: f32,
        commandes: Commandes,
        preferences: &Preferences,
        sol: &dyn Sol,
    ) -> Commandes {
        let c = commandes.bornees();
        self.choc = None;
        self.decor_cede.clear();
        self.decor_touche.clear();
        if preferences.boite == ModeBoite::Manuelle
            && let Some(r) = c.rapport
        {
            let boite = self.fiche.boite.clone();
            self.transmission.passer(&boite, r);
        }
        self.lire_decor(id, dt, sol);
        c
    }

    /// Corps rigide de la caisse pour la résolution des contacts.
    fn corps(&self) -> Corps {
        let rot = Mat3::from_quat(self.rotation);
        Corps {
            id: 0,
            masse: self.fiche.masse_kg,
            inverse: rot * Mat3::from_diagonal(self.inertie.recip()) * rot.transpose(),
            centre: self.centre,
            vitesse: self.vitesse,
            vitesse_angulaire: self.vitesse_angulaire,
            sortie: Vec3::ZERO,
        }
    }

    /// Boîte de la caisse (monde) : largeur et longueur de la fiche, du bas de caisse (0,9 × le plus petit rayon de
    /// roue au-dessus de l'origine) au toit.
    pub fn boite_caisse(&self) -> Boite {
        let [l, hauteur, longueur] = self.fiche.dimensions_m;
        let bas = self.bas_de_caisse();
        Boite {
            centre: self.origine() + self.rotation * Vec3::new(0.0, 0.5 * (bas + hauteur), 0.0),
            rotation: self.rotation,
            demi: Vec3::new(0.5 * l, 0.5 * (hauteur - bas).max(0.05), 0.5 * longueur),
        }
    }

    fn bas_de_caisse(&self) -> f32 {
        self.fiche
            .essieux
            .iter()
            .map(|e| e.rayon_roue_m)
            .fold(f32::MAX, f32::min)
            * 0.9
    }

    /// Lit les plans du décor solide autour de la caisse, une fois par pas fixe : boîte gonflée du trajet du pas
    /// (translation et rotation) et de [`MARGE_DECOR_M`]. Plans non fiables refusés, ordre fixe (tri par `id`).
    fn lire_decor(&mut self, id: u64, dt: f32, sol: &dyn Sol) {
        let mut plans = std::mem::take(&mut self.plans);
        plans.clear();
        let mut boite = self.boite_caisse();
        let trajet = (self.vitesse.length() + self.vitesse_angulaire.length() * boite.demi.length()) * dt;
        if trajet.is_finite() {
            boite.demi += Vec3::splat(trajet.min(VITESSE_MAX * dt) + MARGE_DECOR_M);
        }
        sol.plans_contre_boite(&boite, &mut plans);
        let portee = boite.demi.length() + PLAN_LOIN_M;
        let avant = plans.len();
        plans.retain_mut(|p| {
            let n = p.normale.length();
            let bon = p.point.is_finite()
                && p.normale.is_finite()
                && (0.99..=1.01).contains(&n)
                && p.adherence.is_finite()
                && p.point.distance(boite.centre) <= portee;
            p.normale /= n;
            p.adherence = p.adherence.clamp(0.0, 2.0);
            bon
        });
        plans.sort_by_key(|p| p.id);
        plans.truncate(PLANS_MAX);
        self.plans_ignores += (avant - plans.len()) as u32;
        // Impulsion maximale de chaque obstacle pour ce véhicule ([`Sol::impulsion_max_vehicule_ns`]). Valeur non
        // fiable : pas un nombre = obstacle fixe ; nulle ou négative = l'obstacle ne retient rien, son plan est
        // retiré.
        self.plans_max.clear();
        plans.retain(|p| {
            let max = sol.impulsion_max_vehicule_ns(p.id, id);
            if max <= 0.0 {
                return false;
            }
            self.plans_max
                .push(if max.is_nan() { f32::INFINITY } else { max });
            true
        });
        self.plans = plans;
    }

    /// Points de contact de la caisse (corps `a`) avec les plans du décor, pour [`resoudre`], et sortie de
    /// l'enfoncement (dans `corps.sortie`). Un coin encore devant le plan mais qui l'atteint pendant ce sous-pas
    /// est un contact anticipé : sa vitesse d'approche est bornée à « écart / h », il touche le plan sans y entrer.
    /// Obstacle cassable : ses points portent son budget d'impulsion (`budgets`, créé au premier contact du pas
    /// fixe) ; un obstacle qui a cédé ne donne plus ni point ni sortie.
    fn points_decor(
        &self,
        a: usize,
        h: f32,
        corps: &mut Corps,
        points: &mut Vec<PointContact>,
        budgets: &mut Vec<BudgetDecor>,
    ) {
        if self.plans.is_empty() {
            return;
        }
        let boite = self.boite_caisse();
        let coins = boite.coins();
        let anticipe = (self.vitesse.length() + self.vitesse_angulaire.length() * boite.demi.length()) * h;
        let mut sortie = corps.sortie;
        for (plan, &max) in self.plans.iter().zip(&self.plans_max) {
            let budget = if max.is_finite() {
                let connu = budgets.iter().position(|b| b.vehicule == a && b.id == plan.id);
                let g = connu.unwrap_or_else(|| {
                    budgets.push(BudgetDecor {
                        vehicule: a,
                        id: plan.id,
                        max,
                        rendu: 0.0,
                        cede: false,
                    });
                    budgets.len() - 1
                });
                if budgets[g].cede {
                    continue;
                }
                Some(g)
            } else {
                None
            };
            // Coins enfoncés derrière le plan, les plus profonds d'abord (indice du coin à égalité : ordre fixe).
            let mut enfonces: Vec<(f32, usize)> = coins
                .iter()
                .enumerate()
                .map(|(i, c)| ((plan.point - *c).dot(plan.normale), i))
                .filter(|(d, _)| *d > -anticipe && *d <= ENFONCEMENT_MAX_M)
                .collect();
            if enfonces.is_empty() {
                continue;
            }
            enfonces.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            enfonces.truncate(POINTS_PAR_PLAN);
            let profond = enfonces[0].0.max(0.0);
            if profond > TOLERANCE_ENFONCEMENT_M {
                let pousse = (PART_SORTIE * (profond - TOLERANCE_ENFONCEMENT_M)).min(SORTIE_MAX_M_S * h);
                // Plusieurs plans (coin de deux murs) : chacun pousse selon sa normale, sans s'additionner.
                let deja = sortie.dot(plan.normale);
                if pousse > deja {
                    sortie += plan.normale * (pousse - deja);
                }
            }
            for &(d, i) in &enfonces {
                let r = coins[i] - self.centre;
                let n = plan.normale;
                let vn = (self.vitesse + self.vitesse_angulaire.cross(r)).dot(n);
                let Some(cible) = cible_normale(d, vn, h) else {
                    continue;
                };
                points.push(PointContact {
                    a,
                    b: None,
                    autre: AutreChoc::Decor(plan.id),
                    budget,
                    ra: r,
                    rb: Vec3::ZERO,
                    normale: n,
                    k_normal: corps.raideur_inverse(r, n),
                    cible,
                    mu: FROTTEMENT_CAISSE * plan.adherence,
                    normal: 0.0,
                    tangent: Vec3::ZERO,
                });
            }
        }
        corps.sortie = sortie;
    }

    /// Remet le véhicule au repos sur place si une valeur a divergé (voir « Menaces », `docs/vehicule.md`).
    fn verifier(&mut self) {
        let fini = self.centre.is_finite()
            && self.rotation.is_finite()
            && self.vitesse.is_finite()
            && self.vitesse_angulaire.is_finite()
            && self.transmission.omega_moteur.is_finite()
            && self
                .roues
                .iter()
                .all(|r| r.omega.is_finite() && r.compression.is_finite());
        let borne = self.vitesse.length() <= VITESSE_MAX && self.vitesse_angulaire.length() <= ROTATION_MAX;
        if fini && borne {
            return;
        }
        self.incidents += 1;
        bevy::log::warn!(
            "véhicule « {} » : divergence (fini {fini}, borné {borne}), remis au repos",
            self.fiche.nom
        );
        if !self.centre.is_finite() {
            self.centre = Vec3::ZERO;
        }
        if !self.rotation.is_finite() {
            self.rotation = Quat::IDENTITY;
        }
        self.rotation = self.rotation.normalize();
        self.vitesse = Vec3::ZERO;
        self.vitesse_angulaire = Vec3::ZERO;
        self.transmission.omega_moteur = self.fiche.moteur.ralenti_tr_min * TR_MIN;
        for r in &mut self.roues {
            r.omega = 0.0;
            if !r.compression.is_finite() {
                r.compression = 0.0;
            }
        }
    }

    /// Première moitié d'un sous-pas : efforts (roues, pneus, transmission, caisse sur le sol, air) et nouvelles
    /// vitesses. Les contacts (décor, autres véhicules) agissent ensuite, puis [`Vehicule::positions`].
    fn vitesses(&mut self, h: f32, c: &Commandes, preferences: &Preferences, sol: &dyn Sol) {
        let fiche = Arc::clone(&self.fiche);
        let auto = preferences.boite == ModeBoite::Auto;
        let aides = preferences.aides;
        let vitesse_avant = self.vitesse_avant();

        // Pédales : en boîte auto, marche arrière engagée, l'accélérateur et le frein s'échangent (le frein fait
        // reculer, l'accélérateur freine).
        let recule = auto && self.transmission.rapport_vise < 0;
        let (mut gaz_pied, mut frein) = if recule {
            (c.frein, c.accelerateur)
        } else {
            (c.accelerateur, c.frein)
        };
        if auto {
            // Vitesse de l'arbre de sortie, vue des roues motrices (part de couple × ω).
            let omega_roues: f32 = self
                .roues
                .iter()
                .map(|r| {
                    let sur_essieu = self.roues.iter().filter(|q| q.essieu == r.essieu).count() as f32;
                    fiche.part_couple(r.essieu) / sur_essieu * r.omega
                })
                .sum();
            let boite = fiche.boite.clone();
            self.transmission.piloter_auto(
                &fiche.moteur,
                &boite,
                c.accelerateur,
                c.frein,
                vitesse_avant,
                omega_roues,
                h,
            );
        }
        self.transmission.avancer(h);
        // Maintien à l'arrêt : sans pédale d'accélérateur, un véhicule presque arrêté est tenu.
        if aides.maintien_arret && gaz_pied < 0.02 && vitesse_avant.abs() < 0.3 {
            frein = frein.max(0.3);
        }
        if self.transmission.passage_s > 0.0 {
            gaz_pied = 0.0;
        }

        // Direction : braquage visé selon la vitesse, atteint à vitesse de rotation bornée ; épure d'Ackermann.
        let progressif =
            1.0 / (1.0 + aides.direction_progressive * ops::FloatPow::squared(vitesse_avant.abs() / 25.0));
        for r in &mut self.roues {
            let e = &fiche.essieux[r.essieu];
            let max = e.braquage_max_deg.to_radians();
            if max <= 0.0 {
                continue;
            }
            let delta = c.direction * max * progressif;
            let empattement = (self.reference_z - e.z_m).abs().max(0.5);
            let vise = if delta.abs() < 1e-4 || e.voie_m <= 0.0 {
                delta
            } else {
                // `delta` est le braquage de la roue extérieure ; la roue intérieure braque plus.
                let rayon_ext = empattement / ops::tan(delta.abs());
                let interieure = delta.signum() == r.cote;
                let rayon = if interieure {
                    (rayon_ext - e.voie_m).max(0.5)
                } else {
                    rayon_ext
                };
                delta.signum() * ops::atan(empattement / rayon)
            };
            let pas = max * 3.0 * h;
            r.braquage += (vise - r.braquage).clamp(-pas, pas);
        }

        let haut = self.rotation * Vec3::Y;
        let origine = self.origine();
        let mut force = Vec3::new(0.0, -fiche.masse_kg * G, 0.0);
        let mut couple = Vec3::ZERO;

        // Suspensions : lancer de rayon depuis la position de roue la plus comprimée.
        let n_roues = self.roues.len();
        // Amortissement des chocs (butées, caisse) : critique pour un quart de la masse.
        let amorti_choc = AMORTI_CHOC * 2.0 * ops::sqrt(RAIDEUR_BUTEE * fiche.masse_kg * 0.25);
        let mut fz = vec![0.0_f32; n_roues];
        let mut contacts = vec![None; n_roues];
        for (i, r) in self.roues.iter_mut().enumerate() {
            let e = &fiche.essieux[r.essieu];
            let haut_roue = origine + self.rotation * (r.attache + Vec3::Y * e.course_m);
            let longueur = e.course_m + e.rayon_roue_m;
            let precedente = r.compression;
            match sol.lancer(haut_roue, -haut, longueur) {
                Some(contact) => {
                    let x = longueur - contact.distance;
                    let compression = x.min(e.course_m);
                    let vitesse = (compression - precedente) / h;
                    let amortissement = if vitesse > 0.0 {
                        e.amortissement_compression
                    } else {
                        e.amortissement_detente
                    };
                    // Butée : ressort raide amorti selon la vitesse du point de roue vers le sol (la compression,
                    // bornée à la course, ne bouge plus une fois en butée).
                    let butee = if x > e.course_m {
                        let vn =
                            (self.vitesse + self.vitesse_angulaire.cross(haut_roue - self.centre)).dot(haut);
                        ((x - e.course_m) * RAIDEUR_BUTEE - amorti_choc * vn).max(0.0)
                    } else {
                        0.0
                    };
                    fz[i] = (e.raideur_n_m * compression + amortissement * vitesse + butee).max(0.0);
                    r.compression = compression;
                    r.contact = true;
                    contacts[i] = Some(contact);
                }
                None => {
                    // Roue en l'air : la suspension se détend (la roue suit son ressort).
                    r.compression = (r.compression - h * 2.0).max(0.0);
                    r.contact = false;
                }
            }
        }
        // Antiroulis : entre les deux roues d'un même essieu.
        for (k, e) in fiche.essieux.iter().enumerate() {
            if e.antiroulis_n_m <= 0.0 {
                continue;
            }
            let g = self.roues.iter().position(|r| r.essieu == k && r.cote < 0.0);
            let d = self.roues.iter().position(|r| r.essieu == k && r.cote > 0.0);
            if let (Some(g), Some(d)) = (g, d) {
                let f = e.antiroulis_n_m * (self.roues[g].compression - self.roues[d].compression);
                if self.roues[g].contact {
                    fz[g] = (fz[g] + f).max(0.0);
                }
                if self.roues[d].contact {
                    fz[d] = (fz[d] - f).max(0.0);
                }
            }
        }

        // Pneus : glissements, puis rotation des roues (implicite) couplée au moteur par l'embrayage.
        let boite = &fiche.boite;
        let demultiplication = self.transmission.demultiplication(boite);
        let tr_min = self.transmission.tr_min();
        let mut gaz = fiche.moteur.gaz(tr_min, gaz_pied * self.antipatinage);
        if self.transmission.passage_s > 0.0 {
            gaz = gaz.min(fiche.moteur.gaz(tr_min, 0.0));
        }
        let couple_moteur = fiche.moteur.couple(tr_min, gaz);
        let engagement =
            self.transmission
                .engagement(&fiche.moteur, auto || preferences.embrayage_auto, c.embrayage);
        let capacite = boite.embrayage_n_m * engagement;

        struct Pneu {
            avant: Vec3,
            droite: Vec3,
            point: Vec3,
            vx: f32,
            vy: f32,
            sol: f32,
        }
        let mut pneus: Vec<Option<Pneu>> = Vec::with_capacity(n_roues);
        // Roues en l'air : seule leur inertie (le moteur peut les faire tourner).
        let mut aa: Vec<f32> = self
            .roues
            .iter()
            .map(|r| fiche.essieux[r.essieu].inertie_roue_kg_m2)
            .collect();
        let mut bb: Vec<f32> = self.roues.iter().zip(&aa).map(|(r, a)| a * r.omega).collect();
        for (i, r) in self.roues.iter().enumerate() {
            let e = &fiche.essieux[r.essieu];
            let Some(contact) = contacts[i] else {
                pneus.push(None);
                continue;
            };
            let n = contact.normale;
            let cap = self.rotation * (Quat::from_rotation_y(-r.braquage) * Vec3::NEG_Z);
            let avant = (cap - n * cap.dot(n)).normalize_or_zero();
            let droite = avant.cross(n);
            let point = contact.point;
            let v = self.vitesse + self.vitesse_angulaire.cross(point - self.centre);
            let (vx, vy) = (v.dot(avant), v.dot(droite));
            let rr = e.rayon_roue_m;
            let ef = self
                .courbe
                .efforts(fz[i], vx, vy, r.omega * rr, contact.adherence);
            // Rotation implicite : I (ω' − ω) = h (T − r (Fx + k r (ω' − ω))), soit a ω' = b + h T.
            aa[i] = e.inertie_roue_kg_m2 + h * ef.raideur_x * rr * rr;
            bb[i] = e.inertie_roue_kg_m2 * r.omega - h * ef.x * rr + h * ef.raideur_x * rr * rr * r.omega;
            pneus.push(Some(Pneu {
                avant,
                droite,
                point,
                vx,
                vy,
                sol: contact.adherence,
            }));
        }
        // Part du couple de chaque roue : celle de son essieu (différentiel central à répartition fixe), partagée
        // à égalité entre ses roues (différentiel ouvert). Vitesse d'entrée de la transmission = Σ part × ω.
        let parts: Vec<f32> = self
            .roues
            .iter()
            .map(|r| {
                let sur_essieu = self.roues.iter().filter(|q| q.essieu == r.essieu).count() as f32;
                fiche.part_couple(r.essieu) / sur_essieu
            })
            .collect();
        // Couple transmis par l'embrayage (implicite, voir docs) : moteur et roues motrices résolus ensemble.
        let im = fiche.moteur.inertie_kg_m2;
        let wm = self.transmission.omega_moteur;
        let mut couple_embrayage = 0.0;
        if capacite > 0.0 && demultiplication != 0.0 {
            // ω_entrée' = B + h G T_c A, avec B = Σ p b / a et A = Σ p² / a ; T_c = k (ω_m' − G ω_entrée').
            let (mut b_entree, mut a_entree) = (0.0, 0.0);
            for i in 0..n_roues {
                b_entree += parts[i] * bb[i] / aa[i];
                a_entree += parts[i] * parts[i] / aa[i];
            }
            let k = capacite / EMBRAYAGE_COLLE_RAD_S;
            let x = wm + h * couple_moteur / im - demultiplication * b_entree;
            let denominateur = 1.0 + k * h * (1.0 / im + demultiplication * demultiplication * a_entree);
            couple_embrayage = (k * x / denominateur).clamp(-capacite, capacite);
        }
        self.transmission.omega_moteur = (wm + h * (couple_moteur - couple_embrayage) / im).clamp(
            0.3 * fiche.moteur.ralenti_tr_min * TR_MIN,
            1.05 * fiche.moteur.rupteur_tr_min * TR_MIN,
        );

        // Freins (couples par roue), puis nouvelles vitesses des roues.
        let mut glissement_motrices = 0.0_f32;
        // Effort (N, au contact) que le frein peut tenir, pour une roue serrée et arrêtée (frottement statique).
        let mut capacite_tenue: Vec<Option<f32>> = vec![None; n_roues];
        for i in 0..n_roues {
            let r = &self.roues[i];
            let e = &fiche.essieux[r.essieu];
            let sur_essieu = self.roues.iter().filter(|q| q.essieu == r.essieu).count() as f32;
            let mut frein_roue = frein * fiche.freins.couple_n_m * e.part_freinage / sur_essieu;
            if e.frein_a_main {
                let essieux_fam = fiche.essieux.iter().filter(|q| q.frein_a_main).count().max(1) as f32;
                frein_roue += c.frein_a_main * fiche.freins.frein_a_main_n_m / (essieux_fam * sur_essieu);
            }
            let serree = frein_roue > 0.0;
            frein_roue += self.courbe.roulement * fz[i] * e.rayon_roue_m;
            let moteur_roue = couple_embrayage * demultiplication * parts[i];
            let libre = (bb[i] + h * moteur_roue) / aa[i];
            let delta = h * frein_roue / aa[i];
            let mut omega = libre - libre.signum() * libre.abs().min(delta);
            if let Some(p) = &pneus[i] {
                let rr = e.rayon_roue_m;
                // ABS : la roue freinée ne descend pas sous le glissement du pic (les freins relâchent).
                if aides.abs && frein > 0.0 && p.vx.abs() > 2.0 {
                    let limite = p.vx * (1.0 - self.courbe.kappa_pic) / rr;
                    let bloque = if p.vx > 0.0 {
                        omega < limite && libre >= limite
                    } else {
                        omega > limite && libre <= limite
                    };
                    if bloque {
                        omega = limite;
                    }
                }
                if e.moteur && p.vx.abs() > 1.0 {
                    glissement_motrices = glissement_motrices.max((omega * rr - p.vx) / p.vx.abs());
                }
                // Roue serrée que le frein arrête (rotation exactement nulle) : frottement statique possible.
                if serree && omega == 0.0 && p.vx.abs() < VITESSE_TENUE_FIN {
                    capacite_tenue[i] = Some((frein_roue - moteur_roue.abs()).max(0.0) / rr);
                }
            }
            self.roues[i].omega = omega;
        }
        // Antipatinage : coupe les gaz quand les roues motrices patinent au-delà du pic.
        if aides.antipatinage && gaz_pied > 0.0 {
            let trop = glissement_motrices > self.courbe.kappa_pic * 1.2;
            self.antipatinage = (self.antipatinage + if trop { -8.0 * h } else { 3.0 * h }).clamp(0.2, 1.0);
        } else {
            self.antipatinage = 1.0;
        }

        // Efforts des pneus avec la nouvelle rotation, appliqués au point de contact ; suspension au centre de roue.
        // Roues tenues : effort longitudinal mis de côté, calculé à la fin quand toutes les autres forces sont
        // connues (voir `pneu::effort_tenu`).
        struct Tenue {
            i: usize,
            avant: Vec3,
            point: Vec3,
            vx: f32,
            fz: f32,
            limite: f32,
            courbe_x: f32,
        }
        let mut tenues: Vec<Tenue> = Vec::new();
        // Roues arrêtées (contact et bande de roulement sous la vitesse seuil, freinées ou non) : tenue latérale.
        struct TenueLaterale {
            i: usize,
            droite: Vec3,
            point: Vec3,
            v: f32,
            fz: f32,
            limite: f32,
            courbe_y: f32,
        }
        let mut laterales: Vec<TenueLaterale> = Vec::new();
        let sans_gaz = gaz_pied < 0.02;
        // Effort final (x, y) de chaque roue tenue, pour la borne combinée √(x² + y²) ≤ μ · sol · Fz.
        struct Combine {
            avant: Vec3,
            droite: Vec3,
            point: Vec3,
            x: f32,
            y: f32,
            limite: f32,
            v: f32,
            tenue: bool,
        }
        let mut combines: Vec<Option<Combine>> = (0..n_roues).map(|_| None).collect();
        for i in 0..n_roues {
            let r = &mut self.roues[i];
            let e = &fiche.essieux[r.essieu];
            r.angle = (r.angle + r.omega * h).rem_euclid(std::f32::consts::TAU);
            r.charge = fz[i];
            let Some(p) = &pneus[i] else {
                r.glissement = 0.0;
                continue;
            };
            let rr = e.rayon_roue_m;
            let ef = self.courbe.efforts(fz[i], p.vx, p.vy, r.omega * rr, p.sol);
            r.glissement = ef.glissement;
            let x = match capacite_tenue[i] {
                Some(capacite) if fz[i] > 0.0 => {
                    tenues.push(Tenue {
                        i,
                        avant: p.avant,
                        point: p.point,
                        vx: p.vx,
                        fz: fz[i],
                        limite: (self.courbe.mu * p.sol * fz[i]).min(capacite),
                        courbe_x: ef.x,
                    });
                    0.0
                }
                _ => ef.x,
            };
            let v_contact = ops::hypot(p.vx, p.vy);
            // Sans gaz seulement : au démarrage roues braquées, la tenue latérale (vitesse du centre de masse, sans
            // le lacet) freinerait l'avance le long des roues avant.
            if sans_gaz
                && fz[i] > 0.0
                && v_contact < VITESSE_TENUE_FIN
                && (r.omega * rr).abs() < VITESSE_TENUE_FIN
            {
                laterales.push(TenueLaterale {
                    i,
                    droite: p.droite,
                    point: p.point,
                    v: v_contact.max((r.omega * rr).abs()),
                    fz: fz[i],
                    limite: self.courbe.mu * p.sol * fz[i],
                    courbe_y: ef.y,
                });
            }
            combines[i] = Some(Combine {
                avant: p.avant,
                droite: p.droite,
                point: p.point,
                x,
                y: ef.y,
                limite: self.courbe.mu * p.sol * fz[i],
                v: v_contact.max((r.omega * rr).abs()),
                tenue: capacite_tenue[i].is_some() && fz[i] > 0.0,
            });
            let f = p.avant * x + p.droite * ef.y + haut * fz[i];
            force += f;
            couple += (p.point - self.centre).cross(f);
        }

        // Caisse : coins qui touchent le sol (retournement, talus), ressort raide et frottement.
        let [l, hauteur, longueur] = fiche.dimensions_m;
        let bas = self.bas_de_caisse();
        for (x, y, z) in [
            (-0.5, bas, -0.5),
            (0.5, bas, -0.5),
            (-0.5, bas, 0.5),
            (0.5, bas, 0.5),
            (-0.5, hauteur, -0.5),
            (0.5, hauteur, -0.5),
            (-0.5, hauteur, 0.5),
            (0.5, hauteur, 0.5),
        ] {
            let coin = origine + self.rotation * Vec3::new(x * l, y, z * longueur);
            let Some(contact) = sol.lancer(coin + Vec3::Y * SONDE_COIN_M, -Vec3::Y, SONDE_COIN_M + 1.0)
            else {
                continue;
            };
            let enfoncement = (contact.point - coin).dot(contact.normale);
            if enfoncement <= 0.0 {
                continue;
            }
            let v = self.vitesse + self.vitesse_angulaire.cross(coin - self.centre);
            let vn = v.dot(contact.normale);
            let normal = (RAIDEUR_BUTEE * enfoncement - amorti_choc * vn).max(0.0);
            let vt = v - contact.normale * vn;
            let frottement =
                -vt.normalize_or_zero() * (0.6 * normal).min(vt.length() * fiche.masse_kg * 20.0);
            let f = contact.normale * normal + frottement;
            force += f;
            couple += (coin - self.centre).cross(f);
        }

        // Air.
        let v = self.vitesse.length();
        force += -0.5 * RHO_AIR * fiche.aero.scx_m2 * v * self.vitesse;

        // Frottement statique des roues tenues : ensemble, elles donnent l'effort qui annule la vitesse de la caisse
        // le long de leur axe en un sous-pas (pente, autres efforts compris), partagé selon leur charge et borné
        // roue par roue. Vitesse du centre de masse, pas du contact : le tangage de la caisse sur ses suspensions
        // ne fait pas vibrer l'effort. Sans état : rien ne change dans `EtatDynamique`.
        let charge_tenue: f32 = tenues.iter().map(|t| t.fz).sum();
        if charge_tenue > 0.0 {
            let autres = force;
            for t in &tenues {
                let besoin = -(fiche.masse_kg * self.vitesse.dot(t.avant) / h + autres.dot(t.avant));
                let x = effort_tenu(besoin * t.fz / charge_tenue, t.limite, t.vx, t.courbe_x);
                if let Some(c) = &mut combines[t.i] {
                    c.x = x;
                }
                let f = t.avant * x;
                force += f;
                couple += (t.point - self.centre).cross(f);
            }
        }
        // Tenue latérale des roues arrêtées, même règle de côté. L'effort de la courbe est déjà compté (il amortit
        // le lacet) : on ajoute ce qui manque pour annuler la vitesse latérale du centre de masse, le total de la
        // roue (courbe + ajout) restant borné par μ · sol · Fz.
        let charge_laterale: f32 = laterales.iter().map(|t| t.fz).sum();
        if charge_laterale > 0.0 {
            let autres = force;
            for t in &laterales {
                let manque = -(fiche.masse_kg * self.vitesse.dot(t.droite) / h + autres.dot(t.droite));
                let total = effort_tenu(
                    t.courbe_y + manque * t.fz / charge_laterale,
                    t.limite,
                    t.v,
                    t.courbe_y,
                );
                if let Some(c) = &mut combines[t.i] {
                    c.y = total;
                    c.tenue = true;
                }
                let f = t.droite * (total - t.courbe_y);
                force += f;
                couple += (t.point - self.centre).cross(f);
            }
        }
        // Borne combinée des roues tenues : en diagonale sur une pente, chaque composante sous μ · sol · Fz ne suffit
        // pas (la roue tiendrait jusqu'à √2 fois l'adhérence). Les deux composantes baissent dans la même proportion.
        for c in combines.iter().flatten().filter(|c| c.tenue) {
            let k = reduction_combinee(c.x, c.y, c.limite, c.v);
            if k < 1.0 {
                let f = (c.avant * c.x + c.droite * c.y) * (k - 1.0);
                force += f;
                couple += (c.point - self.centre).cross(f);
            }
        }

        // Intégration du corps.
        self.vitesse += force / fiche.masse_kg * h;
        let rot = Mat3::from_quat(self.rotation);
        let inertie_monde = rot * Mat3::from_diagonal(self.inertie) * rot.transpose();
        let inverse = rot * Mat3::from_diagonal(self.inertie.recip()) * rot.transpose();
        let w = self.vitesse_angulaire;
        self.vitesse_angulaire += inverse * (couple - w.cross(inertie_monde * w)) * h;
    }

    /// Seconde moitié d'un sous-pas : sortie de l'enfoncement, puis positions et orientation.
    fn positions(&mut self, h: f32, sortie: Vec3) {
        self.centre += sortie;
        self.centre += self.vitesse * h;
        let w = self.vitesse_angulaire;
        let dq = Quat::from_xyzw(w.x, w.y, w.z, 0.0) * self.rotation;
        self.rotation = Quat::from_xyzw(
            self.rotation.x + 0.5 * h * dq.x,
            self.rotation.y + 0.5 * h * dq.y,
            self.rotation.z + 0.5 * h * dq.z,
            self.rotation.w + 0.5 * h * dq.w,
        )
        .normalize();
    }
}

/// Un véhicule et ses entrées du pas fixe, pour [`avancer_monde`].
pub struct EntreeVehicule<'a> {
    /// Identifiant réseau stable, le même sur le serveur et sur le client : il fixe l'ordre de la résolution.
    /// Deux entrées de même identifiant gardent l'ordre de la liste (alors le résultat dépend de cet ordre).
    pub id: u64,
    /// Le véhicule.
    pub vehicule: &'a mut Vehicule,
    /// Commandes du conducteur pour ce pas.
    pub commandes: Commandes,
    /// Préférences du conducteur.
    pub preferences: &'a Preferences,
}

/// Avance tous les véhicules de `entrees` de `dt` secondes, au même sous-pas : efforts et vitesses de chacun,
/// puis contacts (décor solide de chaque caisse, caisse contre caisse) résolus ensemble, puis positions.
/// Ordre fixe (tri par [`EntreeVehicule::id`], paires (id min, id max)) : même état d'entrée = même résultat au
/// bit près (spec : `mcf/docs/vehicule-collisions.md`, § 4).
pub fn avancer_monde(dt: f32, entrees: &mut [EntreeVehicule<'_>], sol: &dyn Sol) {
    if !(dt > 0.0 && dt.is_finite()) {
        return;
    }
    entrees.sort_by_key(|e| e.id);
    let commandes: Vec<Commandes> = entrees
        .iter_mut()
        .map(|e| e.vehicule.preparer(e.id, dt, e.commandes, e.preferences, sol))
        .collect();
    let paires = paires_proches(entrees, dt);
    let n = (dt / SOUS_PAS_S).ceil().max(1.0) as usize;
    let h = dt / n as f32;
    let mut corps: Vec<Corps> = Vec::with_capacity(entrees.len());
    let mut points: Vec<PointContact> = Vec::new();
    let mut chocs: Vec<CumulChoc> = Vec::new();
    // Budgets des obstacles cassables : tampon du premier véhicule de la liste triée, vidé et réutilisé. Aucune
    // allocation par pas fixe une fois sa capacité atteinte.
    let mut budgets = entrees
        .first_mut()
        .map(|e| std::mem::take(&mut e.vehicule.budgets))
        .unwrap_or_default();
    budgets.clear();
    for _ in 0..n {
        for (e, c) in entrees.iter_mut().zip(&commandes) {
            e.vehicule.vitesses(h, c, e.preferences, sol);
        }
        corps.clear();
        points.clear();
        for (i, e) in entrees.iter().enumerate() {
            let mut k = e.vehicule.corps();
            k.id = e.id;
            e.vehicule.points_decor(i, h, &mut k, &mut points, &mut budgets);
            corps.push(k);
        }
        for &(i, j) in &paires {
            let a = entrees[i].vehicule.boite_caisse();
            let b = entrees[j].vehicule.boite_caisse();
            points_entre_caisses(i, j, &a, &b, &mut corps, h, &mut points);
        }
        resoudre(&mut corps, &mut points, &mut budgets);
        for b in &mut budgets {
            b.cede |= b.rendu >= b.max * PART_RUPTURE;
        }
        cumuler_chocs(&points, &corps, &mut chocs);
        for (e, k) in entrees.iter_mut().zip(&corps) {
            e.vehicule.vitesse = k.vitesse;
            e.vehicule.vitesse_angulaire = k.vitesse_angulaire;
            e.vehicule.positions(h, k.sortie);
        }
    }
    for c in &chocs {
        // Budget de l'obstacle pour ce véhicule : seul un obstacle cassable (maximum fini) en a un, et un seul.
        let budget = budgets
            .iter()
            .find(|b| b.vehicule == c.vehicule && AutreChoc::Decor(b.id) == c.autre);
        // Obstacle cassable qui a cédé : l'impulsion du choc vaut au moins son maximum (signal de rupture exact,
        // sans dépendre de l'arrondi des sommes).
        let cede = budget.filter(|b| b.cede);
        let choc = ChocVehicule {
            point: c.point / c.impulsion,
            normale: c.normale.try_normalize().unwrap_or(c.premiere),
            impulsion_ns: cede.map_or(c.impulsion, |b| c.impulsion.max(b.max)),
            autre: c.autre,
        };
        let v = &mut entrees[c.vehicule].vehicule;
        if let Some(b) = budget {
            // Deux listes bornées : un obstacle touché sans céder ne prend jamais la place d'un obstacle qui a
            // cédé.
            let (liste, ignores) = if b.cede {
                (&mut v.decor_cede, &mut v.decor_cede_ignores)
            } else {
                (&mut v.decor_touche, &mut v.decor_touche_ignores)
            };
            if liste.len() < DECOR_CHOCS_MAX {
                liste.push(choc);
            } else {
                *ignores = ignores.saturating_add(1);
            }
        }
        if v.choc.is_none_or(|m| choc.impulsion_ns > m.impulsion_ns) {
            v.choc = Some(choc);
        }
    }
    if let Some(e) = entrees.first_mut() {
        e.vehicule.budgets = budgets;
    }
    for e in entrees.iter_mut() {
        e.vehicule.verifier();
    }
}

/// Part du maximum à partir de laquelle un obstacle cassable a cédé. La somme des impulsions est arrondie : sans
/// cette marge, un obstacle au bout de son budget ne céderait pas toujours.
const PART_RUPTURE: f32 = 0.9999;

/// Budget d'impulsion d'un obstacle cassable du décor pour un véhicule, pendant un pas fixe
/// ([`Sol::impulsion_max_vehicule_ns`]).
#[derive(Debug, Clone)]
struct BudgetDecor {
    /// Indice du véhicule dans les entrées.
    vehicule: usize,
    /// [`PlanDecor::id`] de l'obstacle.
    id: u64,
    /// Impulsion maximale (N·s), finie et positive.
    max: f32,
    /// Somme des impulsions normales rendues à ce véhicule depuis le début du pas fixe (tous les points, tous les
    /// sous-pas).
    rendu: f32,
    /// L'obstacle a cédé : il ne pousse plus ce véhicule jusqu'à la fin du pas fixe.
    cede: bool,
}

/// Impulsions reçues par un véhicule d'un même obstacle pendant le pas fixe.
struct CumulChoc {
    vehicule: usize,
    autre: AutreChoc,
    impulsion: f32,
    /// Σ point × impulsion.
    point: Vec3,
    /// Σ normale × impulsion, et la première normale (si la somme s'annule).
    normale: Vec3,
    premiere: Vec3,
}

/// Ajoute les impulsions normales d'un sous-pas aux cumuls par (véhicule, obstacle), dans l'ordre des points.
fn cumuler_chocs(points: &[PointContact], corps: &[Corps], chocs: &mut Vec<CumulChoc>) {
    let mut ajouter = |vehicule: usize, autre: AutreChoc, j: f32, point: Vec3, normale: Vec3| {
        if let Some(c) = chocs
            .iter_mut()
            .find(|c| c.vehicule == vehicule && c.autre == autre)
        {
            c.impulsion += j;
            c.point += point * j;
            c.normale += normale * j;
        } else {
            chocs.push(CumulChoc {
                vehicule,
                autre,
                impulsion: j,
                point: point * j,
                normale: normale * j,
                premiere: normale,
            });
        }
    };
    for p in points {
        if !(p.normal > 0.0 && p.normal.is_finite()) {
            continue;
        }
        let point = corps[p.a].centre + p.ra;
        ajouter(p.a, p.autre, p.normal, point, p.normale);
        if let Some(b) = p.b {
            ajouter(b, AutreChoc::Vehicule(corps[p.a].id), p.normal, point, -p.normale);
        }
    }
}

/// Paires de véhicules (indices dans l'ordre trié, `i < j`) assez proches pour se toucher pendant ce pas fixe :
/// sphères des caisses gonflées du trajet relatif du pas. Une fois par pas fixe, comme la requête du décor.
fn paires_proches(entrees: &[EntreeVehicule<'_>], dt: f32) -> Vec<(usize, usize)> {
    let spheres: Vec<(Vec3, f32, Vec3, f32)> = entrees
        .iter()
        .map(|e| {
            let v = &e.vehicule;
            let boite = v.boite_caisse();
            let rayon = boite.demi.length();
            (
                boite.centre,
                rayon,
                v.vitesse,
                v.vitesse_angulaire.length() * rayon,
            )
        })
        .collect();
    let mut paires = Vec::new();
    for i in 0..spheres.len() {
        for j in i + 1..spheres.len() {
            let (ca, ra, va, ta) = spheres[i];
            let (cb, rb, vb, tb) = spheres[j];
            let trajet = ((va - vb).length() + ta + tb) * dt;
            let portee = ra + rb + trajet.min(2.0 * VITESSE_MAX * dt) + MARGE_DECOR_M;
            // Valeur non finie : la paire est gardée, `verifier` remettra le véhicule au repos.
            let d2 = ca.distance_squared(cb);
            if d2 <= portee * portee || !(d2.is_finite() && portee.is_finite()) {
                paires.push((i, j));
            }
        }
    }
    paires
}

/// Corps rigide d'une caisse pendant la résolution des contacts d'un sous-pas.
struct Corps {
    /// Identifiant réseau du véhicule ([`EntreeVehicule::id`]).
    id: u64,
    masse: f32,
    /// Inverse du tenseur d'inertie (monde).
    inverse: Mat3,
    centre: Vec3,
    vitesse: Vec3,
    vitesse_angulaire: Vec3,
    /// Translation de sortie de l'enfoncement (n'ajoute pas de vitesse).
    sortie: Vec3,
}

impl Corps {
    fn vitesse_point(&self, r: Vec3) -> Vec3 {
        self.vitesse + self.vitesse_angulaire.cross(r)
    }

    /// Inverse de la masse vue au point `r` dans la direction unitaire `d`.
    fn raideur_inverse(&self, r: Vec3, d: Vec3) -> f32 {
        1.0 / self.masse + d.dot((self.inverse * r.cross(d)).cross(r))
    }

    fn impulsion(&mut self, r: Vec3, j: Vec3) {
        self.vitesse += j / self.masse;
        self.vitesse_angulaire += self.inverse * r.cross(j);
    }
}

/// Point de contact : corps `a` contre le décor (`b` vide) ou contre le corps `b`. La normale va de l'obstacle
/// (ou de `b`) vers `a`.
struct PointContact {
    a: usize,
    b: Option<usize>,
    /// Ce que heurte `a` (pour [`ChocVehicule`]).
    autre: AutreChoc,
    /// Obstacle cassable du décor : indice de son [`BudgetDecor`]. `None` : obstacle fixe, ou autre véhicule.
    budget: Option<usize>,
    ra: Vec3,
    rb: Vec3,
    normale: Vec3,
    /// Inverse de la masse effective selon la normale (somme des deux corps).
    k_normal: f32,
    /// Vitesse relative normale visée (restitution, ou approche bornée d'un contact anticipé).
    cible: f32,
    mu: f32,
    /// Impulsions cumulées : normale (≥ 0) et tangente (bornée par `mu × normale`).
    normal: f32,
    tangent: Vec3,
}

impl PointContact {
    fn vitesse_relative(&self, corps: &[Corps]) -> Vec3 {
        let v = corps[self.a].vitesse_point(self.ra);
        match self.b {
            Some(b) => v - corps[b].vitesse_point(self.rb),
            None => v,
        }
    }

    fn raideur_inverse(&self, corps: &[Corps], d: Vec3) -> f32 {
        let k = corps[self.a].raideur_inverse(self.ra, d);
        match self.b {
            Some(b) => k + corps[b].raideur_inverse(self.rb, d),
            None => k,
        }
    }

    fn appliquer(&self, corps: &mut [Corps], j: Vec3) {
        corps[self.a].impulsion(self.ra, j);
        if let Some(b) = self.b {
            corps[b].impulsion(self.rb, -j);
        }
    }
}

/// Vitesse normale visée d'un point d'enfoncement `d` (négatif : encore devant, contact anticipé) et de vitesse
/// relative normale `vn`. `None` : point anticipé qui n'atteint pas le plan pendant ce sous-pas.
fn cible_normale(d: f32, vn: f32, h: f32) -> Option<f32> {
    if d <= 0.0 {
        // Anticipé : approche permise jusqu'au plan, pas au-delà.
        (vn < d / h).then_some(d / h)
    } else if vn < -VITESSE_REBOND_MIN {
        Some(-RESTITUTION * vn)
    } else {
        Some(0.0)
    }
}

/// `p` est dans la boîte agrandie de `marge` sur chaque axe.
fn dans_la_boite(boite: &Boite, p: Vec3, marge: f32) -> bool {
    let local = boite.rotation.inverse() * (p - boite.centre);
    local.x.abs() <= boite.demi.x + marge
        && local.y.abs() <= boite.demi.y + marge
        && local.z.abs() <= boite.demi.z + marge
}

/// Points de contact entre les caisses `a` (corps `ia`) et `b` (corps `ib`), `ia < ib` : normale de la
/// pénétration la plus faible (axes séparateurs, [`plan_boite_contre_boite`]), points = coins de chaque boîte dans
/// l'autre (au plus [`POINTS_PAR_PLAN`], les plus enfoncés), ou un point entre les deux arêtes. Sortie de
/// l'enfoncement partagée selon les masses.
fn points_entre_caisses(
    ia: usize,
    ib: usize,
    a: &Boite,
    b: &Boite,
    corps: &mut [Corps],
    h: f32,
    points: &mut Vec<PointContact>,
) {
    let (ka, kb) = (&corps[ia], &corps[ib]);
    let anticipe = ((ka.vitesse - kb.vitesse).length()
        + ka.vitesse_angulaire.length() * a.demi.length()
        + kb.vitesse_angulaire.length() * b.demi.length())
        * h;
    if !anticipe.is_finite() {
        return;
    }
    let gonflee = Boite {
        demi: b.demi + Vec3::splat(anticipe),
        ..*b
    };
    let Some(plan) = plan_boite_contre_boite(&gonflee, a, 1.0, 0) else {
        return;
    };
    let n = plan.normale; // de B vers A
    let face_b = b.centre + n * b.rayon_sur(n);
    let face_a = a.centre - n * a.rayon_sur(n);
    let marge = anticipe + MARGE_COIN_M;
    let (coins_a, coins_b) = (a.coins(), b.coins());
    // (enfoncement, indice pour l'ordre fixe, point)
    let mut candidats: Vec<(f32, usize, Vec3)> = Vec::with_capacity(16);
    for (i, c) in coins_a.iter().enumerate() {
        if dans_la_boite(b, *c, marge) {
            candidats.push(((face_b - *c).dot(n), i, *c));
        }
    }
    for (i, c) in coins_b.iter().enumerate() {
        if dans_la_boite(a, *c, marge) {
            candidats.push(((*c - face_a).dot(n), 8 + i, *c));
        }
    }
    if candidats.is_empty() {
        // Arête contre arête : aucun coin dans l'autre boîte. Un point entre le coin de A le plus avancé vers B
        // et le coin de B le plus avancé vers A (premier indice à égalité : ordre fixe).
        let pa = coins_a
            .iter()
            .copied()
            .reduce(|m, c| if c.dot(n) < m.dot(n) { c } else { m })
            .unwrap_or(a.centre);
        let pb = coins_b
            .iter()
            .copied()
            .reduce(|m, c| if c.dot(n) > m.dot(n) { c } else { m })
            .unwrap_or(b.centre);
        candidats.push(((pb - pa).dot(n), 16, (pa + pb) * 0.5));
    }
    candidats.retain(|(d, _, _)| *d > -anticipe && *d <= ENFONCEMENT_MAX_M);
    if candidats.is_empty() {
        return;
    }
    candidats.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1.cmp(&y.1)));
    candidats.truncate(POINTS_PAR_PLAN);
    let profond = candidats[0].0.max(0.0);
    if profond > TOLERANCE_ENFONCEMENT_M {
        let pousse = (PART_SORTIE * (profond - TOLERANCE_ENFONCEMENT_M)).min(SORTIE_MAX_M_S * h);
        let (ma, mb) = (corps[ia].masse, corps[ib].masse);
        corps[ia].sortie += n * (pousse * mb / (ma + mb));
        corps[ib].sortie -= n * (pousse * ma / (ma + mb));
    }
    for &(d, _, p) in &candidats {
        let mut point = PointContact {
            a: ia,
            b: Some(ib),
            autre: AutreChoc::Vehicule(corps[ib].id),
            budget: None,
            ra: p - corps[ia].centre,
            rb: p - corps[ib].centre,
            normale: n,
            k_normal: 0.0,
            cible: 0.0,
            mu: FROTTEMENT_CAISSE,
            normal: 0.0,
            tangent: Vec3::ZERO,
        };
        let vn = point.vitesse_relative(corps).dot(n);
        let Some(cible) = cible_normale(d, vn, h) else {
            continue;
        };
        point.cible = cible;
        point.k_normal = point.raideur_inverse(corps, n);
        points.push(point);
    }
}

/// Impulsions des contacts : normale (restitution, non négative, cumulée) puis frottement de Coulomb (cumulé,
/// borné par `mu × normale`), [`ITERATIONS_CONTACT`] passes dans l'ordre de `points` (ordre fixe). Obstacle
/// cassable : la somme des impulsions normales de ses points reste sous son budget ([`BudgetDecor`]).
fn resoudre(corps: &mut [Corps], points: &mut [PointContact], budgets: &mut [BudgetDecor]) {
    if points.is_empty() {
        return;
    }
    for _ in 0..ITERATIONS_CONTACT {
        for p in points.iter_mut() {
            let vn = p.vitesse_relative(corps).dot(p.normale);
            let ancien = p.normal;
            let mut normal = (ancien + (p.cible - vn) / p.k_normal).max(0.0);
            if let Some(g) = p.budget {
                let b = &mut budgets[g];
                // Ce qui reste du budget pour ce point : le maximum, moins la part des autres points.
                let libre = (b.max - (b.rendu - ancien)).max(0.0);
                normal = normal.min(libre);
                b.rendu += normal - ancien;
            }
            p.normal = normal;
            p.appliquer(corps, p.normale * (p.normal - ancien));

            let v = p.vitesse_relative(corps);
            let vt = v - p.normale * v.dot(p.normale);
            let lt = vt.length();
            if lt < 1e-6 {
                continue;
            }
            let t = vt / lt;
            let k_t = p.raideur_inverse(corps, t);
            let ancien = p.tangent;
            let mut total = ancien - t * (lt / k_t);
            let max = p.mu * p.normal;
            if total.length() > max {
                total = total.normalize_or_zero() * max;
            }
            p.tangent = total;
            p.appliquer(corps, total - ancien);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fiche::BERLINE,
        sol::{Boite, Contact, SolAvecBoites},
    };

    /// Sol plan et un poteau cassable qui ne cède jamais : maximum fini, très grand.
    struct PoteauSolide(SolAvecBoites);

    impl Sol for PoteauSolide {
        fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
            self.0.lancer(origine, direction, longueur)
        }

        fn plans_contre_boite(&self, boite: &Boite, sortie: &mut Vec<PlanDecor>) {
            self.0.plans_contre_boite(boite, sortie);
        }

        fn impulsion_max_ns(&self, _id: u64) -> f32 {
            1.0e9
        }
    }

    #[test]
    fn tampon_des_budgets_reutilise() {
        // Condition de Boss : aucune allocation par pas fixe. Le tampon des budgets garde la même adresse et la
        // même capacité d'un pas à l'autre.
        let fiche = Fiche::lire(BERLINE.as_bytes()).expect("la berline de référence est valide");
        let mut v = Vehicule::nouveau(Arc::new(fiche), Vec3::ZERO, Quat::IDENTITY);
        v.vitesse = v.avant() * 5.0;
        let avant_z = v
            .boite_caisse()
            .coins()
            .iter()
            .map(|c| c.z)
            .fold(f32::MAX, f32::min);
        let sol = PoteauSolide(SolAvecBoites {
            boites: vec![Boite {
                centre: Vec3::new(0.0, 1.5, avant_z - 0.5),
                rotation: Quat::IDENTITY,
                demi: Vec3::new(0.1, 1.5, 0.1),
            }],
            ..SolAvecBoites::default()
        });
        let prefs = Preferences::default();
        let mut tampon: Option<(*const BudgetDecor, usize)> = None;
        let mut pas_avec_budget = 0;
        for _ in 0..60 {
            v.avancer(1.0 / 30.0, Commandes::default(), &prefs, &sol);
            if v.budgets.is_empty() {
                continue;
            }
            pas_avec_budget += 1;
            let ici = (v.budgets.as_ptr(), v.budgets.capacity());
            assert_eq!(
                *tampon.get_or_insert(ici),
                ici,
                "le tampon des budgets est recréé"
            );
        }
        assert!(
            pas_avec_budget >= 2,
            "le poteau doit donner un budget : {pas_avec_budget} pas"
        );
    }
}

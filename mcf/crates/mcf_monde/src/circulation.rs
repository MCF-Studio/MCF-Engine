//! Graphe de circulation (B-06, `mcf/docs/mcf-monde.md`) : voies par sens dérivées du réseau, mouvements permis aux
//! carrefours avec leur courbe, priorités, feux rattachés. Le graphe ne simule rien : il dit où sont les voies, quels
//! mouvements sont permis et qui a la priorité. Le serveur et le client construisent le même graphe depuis les mêmes
//! fichiers : ordre des `Id`, seulement `+ − × / sqrt` et `libm`.
//!
//! Menace : carte piégée qui fait exploser le graphe. Mesure : plafonds [`LimitesCirculation`] vérifiés pendant la
//! construction, refus explicite au-delà, jamais de troncature.

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_1_SQRT_2, TAU};

use mcf_carte::geometrie::GeoReseau;
use mcf_carte::relief::{AltitudesReseau, Relief};
use mcf_carte::reseau::{MAX_VOIES_PAR_SENS, RegleNoeud, Reseau};
use mcf_carte::{Id, ObjetDecor};
use mcf_geo::{ClasseRoute, P2, TableProfils};

use crate::commun::{
    BrasOriente, Grille, PlafondsGrille, bras_des_noeuds, bras_tries, direction, distance3, parcourir_ligne,
};
use crate::monde::BlocId;

/// Pas maximal entre deux points d'une voie (m, dans le plan) : les longs segments sont subdivisés pour que le Y suive
/// le profil en long.
pub const PAS_VOIE_M: f64 = 10.0;
/// Distance maximale entre un feu et le carrefour auquel il est rattaché (m).
pub const RAYON_FEU_M: f64 = 30.0;
/// Rayon maximal d'une recherche de voie proche (m).
pub const RAYON_PROCHE_MAX_M: f64 = 256.0;
/// Modèle de décor d'un feu tricolore (ou préfixe suivi de `_`).
pub const MODELE_FEU: &str = "feu_tricolore";
/// Pas des courbes de mouvement (m).
const PAS_MOUVEMENT_M: f64 = 2.0;
/// Points d'une courbe de Bézier (au moins, au plus).
const POINTS_BEZIER: (usize, usize) = (4, 32);
/// Points d'un arc de rond-point (au moins, au plus).
const POINTS_ARC: (usize, usize) = (4, 64);
/// Distance des points de contrôle d'une courbe de Bézier, en part de la corde.
const CONTROLE_BEZIER: f64 = 0.4;

/// Sens de circulation sur un tronçon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sens {
    /// De `de` vers `vers` (sens du tracé).
    Direct,
    /// De `vers` vers `de`.
    Inverse,
}

/// Identifiant stable d'une voie : ne dépend que de la carte (tronçon, sens, rang).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VoieId {
    /// Tronçon.
    pub troncon: Id,
    /// Sens de circulation.
    pub sens: Sens,
    /// Rang : 0 = la voie la plus à droite (côté trottoir).
    pub rang: u8,
}

/// Voie de circulation : une file, dans un sens.
#[derive(Debug, Clone, PartialEq)]
pub struct Voie {
    /// Identifiant stable.
    pub id: VoieId,
    /// Classe du tronçon.
    pub classe: ClasseRoute,
    /// Nœud de départ (dans le sens de marche).
    pub de: Id,
    /// Nœud d'arrivée.
    pub vers: Id,
    /// Largeur (m).
    pub largeur_m: f64,
    /// Vitesse permise (m/s).
    pub vitesse_m_s: f64,
    /// Points `[x, y, z]` (m), dans le sens de marche.
    pub points: Vec<[f64; 3]>,
    /// Longueur 3D (m).
    pub longueur_m: f64,
    /// Abscisse 3D de chaque point (m).
    abscisses: Vec<f64>,
}

impl Voie {
    /// Point de la voie à l'abscisse `abscisse_m` (m depuis le début), ramenée dans [0 ; longueur].
    pub fn point_a(&self, abscisse_m: f64) -> [f64; 3] {
        let n = self.points.len().min(self.abscisses.len());
        if n < 2 {
            return self.points.first().copied().unwrap_or_default();
        }
        let s = if abscisse_m.is_nan() {
            0.0
        } else {
            abscisse_m.clamp(0.0, self.longueur_m)
        };
        if s >= self.abscisses[n - 1] {
            return self.points[n - 1];
        }
        let i = self.abscisses[..n].partition_point(|&a| a < s).clamp(1, n - 1);
        let (a0, a1) = (self.abscisses[i - 1], self.abscisses[i]);
        let t = if a1 > a0 { (s - a0) / (a1 - a0) } else { 0.0 };
        lerp3(self.points[i - 1], self.points[i], t)
    }
}

/// Nature d'un mouvement à un carrefour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GenreMouvement {
    /// Tourner à droite.
    Droite,
    /// Tout droit (écart d'au plus 45°, ou nœud de deux bras).
    ToutDroit,
    /// Tourner à gauche.
    Gauche,
    /// Demi-tour (impasse, bras sans autre sortie, rond-point).
    DemiTour,
}

/// Priorité d'un bras entrant, copiée sur ses mouvements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Priorite {
    /// Passe sans céder.
    Prioritaire,
    /// Cède aux véhicules venant de droite.
    PrioriteADroite,
    /// Cède le passage.
    Cede,
    /// Marque l'arrêt, puis cède le passage.
    Stop,
    /// Feu tricolore : le jeu calcule le cycle (heure du monde, `Id` du nœud) ; les bras d'une même phase ont le vert
    /// ensemble.
    Feu {
        /// Phase du bras (0 à `phases − 1`).
        phase: u8,
    },
}

/// Mouvement permis à un carrefour : d'une voie entrante à une voie sortante.
#[derive(Debug, Clone, PartialEq)]
pub struct Mouvement {
    /// Voie entrante (numéro).
    pub de: u32,
    /// Voie sortante (numéro).
    pub vers: u32,
    /// Nœud du réseau.
    pub noeud: Id,
    /// Nature.
    pub genre: GenreMouvement,
    /// Priorité du bras entrant.
    pub priorite: Priorite,
    /// Courbe `[x, y, z]` (m), de la fin de la voie entrante au début de la voie sortante.
    pub points: Vec<[f64; 3]>,
    /// Longueur 3D (m).
    pub longueur_m: f64,
}

/// Bras d'un carrefour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrasCirculation {
    /// Tronçon.
    pub troncon: Id,
    /// Le tronçon part-il du nœud (`de` = le nœud) ?
    pub depart: bool,
    /// Direction sortante (unitaire, dans le plan `(x, z)`).
    pub direction: P2,
    /// Priorité des véhicules qui entrent dans le carrefour par ce bras.
    pub priorite: Priorite,
}

/// Carrefour (nœud du réseau avec au moins un bras où l'on circule).
#[derive(Debug, Clone, PartialEq)]
pub struct CarrefourCirculation {
    /// Nœud du réseau.
    pub noeud: Id,
    /// Règle posée sur le nœud (`None` : priorité par classe).
    pub regle: Option<RegleNoeud>,
    /// Rond-point.
    pub rond_point: bool,
    /// Bras, triés par angle de leur direction sortante.
    pub bras: Vec<BrasCirculation>,
    /// Feux rattachés (objets de décor), dans l'ordre des `Id`.
    pub feux: Vec<Id>,
    /// Nombre de phases des feux (0 sans feu).
    pub phases: u8,
}

/// Bilan de la construction.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BilanCirculation {
    /// Voies.
    pub voies: usize,
    /// Mouvements.
    pub mouvements: usize,
    /// Carrefours de trois bras ou plus.
    pub carrefours: usize,
    /// Feux rattachés à un carrefour.
    pub feux_rattaches: usize,
    /// Feux sans carrefour à moins de [`RAYON_FEU_M`].
    pub feux_orphelins: usize,
    /// Voies sans mouvement entrant ou sans mouvement sortant (0 attendu sur la carte du jeu).
    pub voies_orphelines: usize,
    /// Points des voies et des mouvements.
    pub points: usize,
    /// Somme des longueurs des voies et des mouvements (m).
    pub longueur_totale_m: f64,
}

/// Voie trouvée par [`GrapheCirculation::voie_proche`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoieProche {
    /// Numéro de la voie.
    pub voie: u32,
    /// Abscisse du point le plus proche (m depuis le début de la voie).
    pub abscisse_m: f64,
    /// Distance 3D (m).
    pub distance_m: f64,
}

/// Plafonds du graphe de circulation : au-delà, refus explicite à la construction du monde, jamais de troncature.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct LimitesCirculation {
    /// Voies.
    pub voies: usize,
    /// Mouvements.
    pub mouvements: usize,
    /// Points des voies et des mouvements.
    pub points: usize,
    /// Somme des longueurs des voies et des mouvements (m).
    pub longueur_totale_m: f64,
    /// Entrées de chaque index (cases des segments, des carrefours ; blocs des voies).
    pub entrees_index: usize,
    /// Éléments de la liste « grands » d'un index (plus de 1 024 cases).
    pub grands_elements: usize,
}

impl Default for LimitesCirculation {
    fn default() -> Self {
        LimitesCirculation {
            voies: 1_000_000,
            mouvements: 4_000_000,
            points: 20_000_000,
            longueur_totale_m: 40_000_000.0,
            entrees_index: 20_000_000,
            grands_elements: 256,
        }
    }
}

/// Règle de circulation d'une classe de route.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegleClasse {
    /// Voies par sens par défaut (0 : aucune circulation), au plus [`MAX_VOIES_PAR_SENS`].
    pub voies_par_sens: u8,
    /// Vitesse permise (km/h).
    pub vitesse_kmh: f64,
    /// Rang de priorité : le plus haut rang d'un carrefour a la priorité.
    pub rang: u8,
}

/// Règles par classe (à revoir avec Game : G-58).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReglesClasse {
    /// `sentier`.
    pub sentier: RegleClasse,
    /// `chemin_terre`.
    pub chemin_terre: RegleClasse,
    /// `ruelle`.
    pub ruelle: RegleClasse,
    /// `rue`.
    pub rue: RegleClasse,
    /// `route`.
    pub route: RegleClasse,
    /// `avenue`.
    pub avenue: RegleClasse,
    /// `voie_rapide`.
    pub voie_rapide: RegleClasse,
    /// `autoroute`.
    pub autoroute: RegleClasse,
}

const fn regle(voies_par_sens: u8, vitesse_kmh: f64, rang: u8) -> RegleClasse {
    RegleClasse {
        voies_par_sens,
        vitesse_kmh,
        rang,
    }
}

impl ReglesClasse {
    /// Valeurs par défaut (spec B-06).
    pub const DEFAUT: Self = ReglesClasse {
        sentier: regle(0, 0.0, 0),
        chemin_terre: regle(1, 30.0, 1),
        ruelle: regle(1, 30.0, 2),
        rue: regle(1, 50.0, 3),
        route: regle(1, 80.0, 4),
        avenue: regle(2, 50.0, 5),
        voie_rapide: regle(2, 90.0, 6),
        autoroute: regle(2, 130.0, 7),
    };

    /// Règle d'une classe.
    pub const fn get(&self, classe: ClasseRoute) -> &RegleClasse {
        match classe {
            ClasseRoute::Sentier => &self.sentier,
            ClasseRoute::CheminTerre => &self.chemin_terre,
            ClasseRoute::Ruelle => &self.ruelle,
            ClasseRoute::Rue => &self.rue,
            ClasseRoute::Route => &self.route,
            ClasseRoute::Avenue => &self.avenue,
            ClasseRoute::VoieRapide => &self.voie_rapide,
            ClasseRoute::Autoroute => &self.autoroute,
        }
    }

    /// Refus d'une règle hors bornes (voies, vitesse non finie ou négative).
    pub fn valider(&self) -> Result<(), String> {
        for classe in ClasseRoute::TOUTES {
            let r = self.get(classe);
            if r.voies_par_sens > MAX_VOIES_PAR_SENS {
                return Err(format!(
                    "{} : plus de {MAX_VOIES_PAR_SENS} voies par sens",
                    classe.id()
                ));
            }
            if !(r.vitesse_kmh.is_finite() && r.vitesse_kmh >= 0.0) {
                return Err(format!("{} : vitesse invalide", classe.id()));
            }
        }
        Ok(())
    }
}

impl Default for ReglesClasse {
    fn default() -> Self {
        Self::DEFAUT
    }
}

/// Réglages du graphe de circulation.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct OptionsCirculation {
    /// Plafonds (refus explicite au-delà).
    pub limites: LimitesCirculation,
    /// Règles par classe.
    pub regles: ReglesClasse,
}

/// Liste d'adjacence compacte : mouvements de chaque voie, par numéro croissant.
#[derive(Debug, Clone, Default)]
struct Adjacence {
    debuts: Vec<u32>,
    liste: Vec<u32>,
}

impl Adjacence {
    fn construire(nb_voies: usize, mouvements: &[Mouvement], cle: impl Fn(&Mouvement) -> u32) -> Self {
        let mut debuts = vec![0u32; nb_voies + 1];
        for m in mouvements {
            debuts[cle(m) as usize + 1] += 1;
        }
        for i in 0..nb_voies {
            debuts[i + 1] += debuts[i];
        }
        let mut curseur = debuts.clone();
        let mut liste = vec![0u32; mouvements.len()];
        for (i, m) in mouvements.iter().enumerate() {
            let k = &mut curseur[cle(m) as usize];
            liste[*k as usize] = i as u32;
            *k += 1;
        }
        Adjacence { debuts, liste }
    }

    fn de(&self, voie: u32) -> &[u32] {
        let v = voie as usize;
        match (self.debuts.get(v), self.debuts.get(v + 1)) {
            (Some(&a), Some(&b)) => self.liste.get(a as usize..b as usize).unwrap_or(&[]),
            _ => &[],
        }
    }
}

/// Graphe de circulation d'un monde. Les numéros de voie et de mouvement valent pour ce monde seulement (une retouche
/// de la carte les change) ; [`VoieId`] ne change pas tant que le tronçon et son nombre de voies ne changent pas.
#[derive(Debug, Clone, Default)]
pub struct GrapheCirculation {
    voies: Vec<Voie>,
    numeros: BTreeMap<VoieId, u32>,
    mouvements: Vec<Mouvement>,
    sortants: Adjacence,
    entrants: Adjacence,
    carrefours: BTreeMap<Id, CarrefourCirculation>,
    /// Segments indexés : (voie, indice du premier point). Le numéro d'un segment est celui de la grille.
    segments: Vec<(u32, u32)>,
    grille: Grille,
    blocs: BTreeMap<BlocId, Vec<u32>>,
    bilan: BilanCirculation,
}

/// Données de la carte lues par la construction.
pub(crate) struct Entrees<'a> {
    pub(crate) reseau: &'a Reseau,
    pub(crate) geo: &'a GeoReseau,
    pub(crate) altitudes: &'a AltitudesReseau,
    pub(crate) profils: &'a TableProfils,
    pub(crate) decor: &'a BTreeMap<Id, ObjetDecor>,
    pub(crate) terrain: &'a Relief,
    /// Coin minimal de la grille des blocs (m).
    pub(crate) origine: P2,
    /// Côté d'un bloc (m).
    pub(crate) cote_bloc_m: f64,
    /// Blocs en X et en Z.
    pub(crate) nb_blocs: (u32, u32),
}

impl GrapheCirculation {
    /// Voies ; l'indice est le numéro de la voie.
    pub fn voies(&self) -> &[Voie] {
        &self.voies
    }

    /// Numéro de la voie `id` (`None` si elle n'existe pas dans ce monde).
    pub fn voie(&self, id: VoieId) -> Option<u32> {
        self.numeros.get(&id).copied()
    }

    /// Mouvements ; l'indice est le numéro du mouvement.
    pub fn mouvements(&self) -> &[Mouvement] {
        &self.mouvements
    }

    /// Mouvements qui partent de la fin de la voie, par numéro croissant (aucun si la voie est hors du graphe).
    pub fn sortants(&self, voie: u32) -> impl Iterator<Item = u32> + '_ {
        self.sortants.de(voie).iter().copied()
    }

    /// Mouvements qui arrivent au début de la voie, par numéro croissant.
    pub fn entrants(&self, voie: u32) -> impl Iterator<Item = u32> + '_ {
        self.entrants.de(voie).iter().copied()
    }

    /// Carrefour d'un nœud du réseau (règle, feux, priorité par bras).
    pub fn carrefour(&self, noeud: Id) -> Option<&CarrefourCirculation> {
        self.carrefours.get(&noeud)
    }

    /// Carrefours, dans l'ordre des `Id`.
    pub fn carrefours(&self) -> impl Iterator<Item = &CarrefourCirculation> {
        self.carrefours.values()
    }

    /// Voie la plus proche de `p` (distance 3D : un pont et la route dessous restent distincts), à au plus `rayon_m`
    /// (borné à [`RAYON_PROCHE_MAX_M`]). Égalité : plus petit numéro de voie, puis plus petite abscisse. `None` :
    /// aucune voie dans le rayon, ou nombres non finis, rayon négatif.
    pub fn voie_proche(&self, p: [f64; 3], rayon_m: f64) -> Option<VoieProche> {
        if !p.iter().all(|v| v.is_finite()) || rayon_m.is_nan() || rayon_m < 0.0 {
            return None;
        }
        let r = rayon_m.min(RAYON_PROCHE_MAX_M);
        let mut meilleur: Option<VoieProche> = None;
        self.grille
            .pour_chaque([p[0] - r, p[2] - r], [p[0] + r, p[2] + r], |s| {
                let Some(&(v, i)) = self.segments.get(s as usize) else {
                    return;
                };
                let voie = &self.voies[v as usize];
                let i = i as usize;
                let (a, b) = (voie.points[i], voie.points[i + 1]);
                let (t, q) = projeter(p, a, b);
                let d = distance3(p, q);
                if d > r {
                    return;
                }
                let abscisse_m = voie.abscisses[i] + (voie.abscisses[i + 1] - voie.abscisses[i]) * t;
                let mieux = meilleur.is_none_or(|m| {
                    d.total_cmp(&m.distance_m)
                        .then(v.cmp(&m.voie))
                        .then(abscisse_m.total_cmp(&m.abscisse_m))
                        .is_lt()
                });
                if mieux {
                    meilleur = Some(VoieProche {
                        voie: v,
                        abscisse_m,
                        distance_m: d,
                    });
                }
            });
        meilleur
    }

    /// Voies qui passent dans le bloc, par numéro croissant (vide hors carte ou sans voie).
    pub fn voies_du_bloc(&self, bloc: BlocId) -> &[u32] {
        self.blocs.get(&bloc).map(Vec::as_slice).unwrap_or_default()
    }

    /// Bilan de la construction.
    pub fn bilan(&self) -> &BilanCirculation {
        &self.bilan
    }

    /// Construit le graphe d'une carte. Refus explicite (message) si une règle est invalide ou si un plafond est
    /// dépassé.
    pub(crate) fn construire(e: &Entrees<'_>, o: &OptionsCirculation) -> Result<Self, String> {
        o.regles.valider()?;
        let mut c = Constructeur {
            limites: &o.limites,
            regles: &o.regles,
            g: GrapheCirculation::default(),
            par_sens: BTreeMap::new(),
        };
        c.voies(e)?;
        let noeuds: Vec<(Id, Vec<BrasOriente>)> = bras_des_noeuds(e.reseau, e.geo)
            .iter()
            .map(|(nid, liste)| {
                let tries: Vec<BrasOriente> = bras_tries(liste, e.geo)
                    .into_iter()
                    .filter(|b| !c.entrees(b).is_empty() || !c.sorties(b).is_empty())
                    .collect();
                (*nid, tries)
            })
            .filter(|(_, tries)| !tries.is_empty())
            .collect();
        let mut feux = c.rattacher_feux(e, &noeuds)?;
        for (nid, tries) in &noeuds {
            c.carrefour(e, *nid, tries, feux.remove(nid).unwrap_or_default())?;
        }
        c.indexer(e)?;
        Ok(c.finir())
    }
}

struct Constructeur<'a> {
    limites: &'a LimitesCirculation,
    regles: &'a ReglesClasse,
    g: GrapheCirculation,
    /// Voies de chaque (tronçon, sens), par rang.
    par_sens: BTreeMap<(Id, Sens), Vec<u32>>,
}

impl Constructeur<'_> {
    fn plafonds(&self) -> PlafondsGrille {
        PlafondsGrille {
            entrees: self.limites.entrees_index,
            grands: self.limites.grands_elements,
        }
    }

    fn voies_de(&self, troncon: Id, sens: Sens) -> &[u32] {
        self.par_sens
            .get(&(troncon, sens))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Voies qui arrivent au nœud par ce bras.
    fn entrees(&self, b: &BrasOriente) -> &[u32] {
        self.voies_de(b.troncon, if b.depart { Sens::Inverse } else { Sens::Direct })
    }

    /// Voies qui quittent le nœud par ce bras.
    fn sorties(&self, b: &BrasOriente) -> &[u32] {
        self.voies_de(b.troncon, if b.depart { Sens::Direct } else { Sens::Inverse })
    }

    /// Voies de chaque tronçon, dans l'ordre des `Id`.
    fn voies(&mut self, e: &Entrees<'_>) -> Result<(), String> {
        for (id, t) in &e.reseau.troncons {
            let Some(g) = e.geo.troncons.get(id) else {
                continue;
            };
            let regle = *self.regles.get(t.classe);
            if regle.voies_par_sens == 0 {
                continue;
            }
            let n = t
                .voies
                .unwrap_or(regle.voies_par_sens)
                .clamp(1, MAX_VOIES_PAR_SENS);
            let abscisses = g.abscisses_rognees();
            if g.axe_rogne.len() < 2 || abscisses.len() < 2 {
                continue;
            }
            let profil = e.profils.get(t.classe);
            let total = if t.sens_unique { n } else { 2 * n };
            let largeur_m = (profil.chaussee_m - profil.terre_plein_m) / f64::from(total);
            if largeur_m.is_nan() || largeur_m <= 0.0 {
                continue;
            }
            let profil_long = e.altitudes.troncons.get(id);
            let sens: &[Sens] = if t.sens_unique {
                &[Sens::Direct]
            } else {
                &[Sens::Direct, Sens::Inverse]
            };
            for &s in sens {
                for rang in 0..n {
                    // Centre de la voie, compté à gauche du tracé (`decaler`) ; circulation à droite.
                    let d = if t.sens_unique {
                        -profil.chaussee_m * 0.5 + (f64::from(rang) + 0.5) * largeur_m
                    } else {
                        let ecart = profil.terre_plein_m * 0.5 + (f64::from(n - rang) - 0.5) * largeur_m;
                        match s {
                            Sens::Direct => -ecart,
                            Sens::Inverse => ecart,
                        }
                    };
                    let ligne = mcf_geo::decaler(&g.axe_rogne, d);
                    let (deja, max) = (self.g.bilan.points, self.limites.points);
                    let mut points = Vec::new();
                    parcourir_ligne(&ligne, &abscisses, profil_long, e.terrain, PAS_VOIE_M, |p| {
                        if deja + points.len() >= max {
                            return Err(format!("plus de {max} points"));
                        }
                        points.push(p);
                        Ok(())
                    })?;
                    if points.len() < 2 {
                        continue;
                    }
                    let (de, vers) = match s {
                        Sens::Direct => (t.de, t.vers),
                        Sens::Inverse => {
                            points.reverse();
                            (t.vers, t.de)
                        }
                    };
                    let (abscisses_3d, longueur_m) = abscisses3(&points);
                    self.pousser_voie(Voie {
                        id: VoieId {
                            troncon: *id,
                            sens: s,
                            rang,
                        },
                        classe: t.classe,
                        de,
                        vers,
                        largeur_m,
                        vitesse_m_s: regle.vitesse_kmh / 3.6,
                        points,
                        longueur_m,
                        abscisses: abscisses_3d,
                    })?;
                }
            }
        }
        Ok(())
    }

    fn compter(&mut self, points: usize, longueur_m: f64) -> Result<(), String> {
        let b = &mut self.g.bilan;
        b.points += points;
        if b.points > self.limites.points {
            return Err(format!("plus de {} points", self.limites.points));
        }
        b.longueur_totale_m += longueur_m;
        let total = b.longueur_totale_m;
        if total.is_nan() || total > self.limites.longueur_totale_m {
            return Err(format!(
                "longueur totale au-delà de {} m",
                self.limites.longueur_totale_m
            ));
        }
        Ok(())
    }

    fn pousser_voie(&mut self, v: Voie) -> Result<(), String> {
        let max = self.limites.voies.min(u32::MAX as usize);
        if self.g.voies.len() >= max {
            return Err(format!("plus de {max} voies"));
        }
        self.compter(v.points.len(), v.longueur_m)?;
        let numero = self.g.voies.len() as u32;
        self.g.numeros.insert(v.id, numero);
        self.par_sens
            .entry((v.id.troncon, v.id.sens))
            .or_default()
            .push(numero);
        self.g.voies.push(v);
        Ok(())
    }

    fn pousser_mouvement(&mut self, m: Mouvement) -> Result<(), String> {
        let max = self.limites.mouvements.min(u32::MAX as usize);
        if self.g.mouvements.len() >= max {
            return Err(format!("plus de {max} mouvements"));
        }
        self.compter(m.points.len(), m.longueur_m)?;
        self.g.mouvements.push(m);
        Ok(())
    }

    /// Feux du décor rattachés au carrefour de trois bras ou plus le plus proche, à moins de [`RAYON_FEU_M`]
    /// (égalité : plus petit `Id`) ; les autres sont comptés orphelins.
    fn rattacher_feux(
        &mut self,
        e: &Entrees<'_>,
        noeuds: &[(Id, Vec<BrasOriente>)],
    ) -> Result<BTreeMap<Id, Vec<Id>>, String> {
        let mut grille = Grille::default();
        let mut positions: Vec<(Id, P2)> = Vec::new();
        for (nid, tries) in noeuds {
            if tries.len() < 3 {
                continue;
            }
            let Some(n) = e.reseau.noeuds.get(nid) else {
                continue;
            };
            grille
                .ajouter(n.position, n.position, self.plafonds())
                .map_err(|m| format!("carrefours : {m}"))?;
            positions.push((*nid, n.position));
        }
        let mut feux: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        for (fid, o) in e.decor {
            let est_feu = o.modele == MODELE_FEU
                || o.modele
                    .strip_prefix(MODELE_FEU)
                    .is_some_and(|reste| reste.starts_with('_'));
            if !est_feu {
                continue;
            }
            let (p, r) = (o.position, RAYON_FEU_M);
            let mut meilleur: Option<(f64, Id)> = None;
            grille.pour_chaque([p[0] - r, p[1] - r], [p[0] + r, p[1] + r], |k| {
                let Some(&(nid, q)) = positions.get(k as usize) else {
                    return;
                };
                let d = mcf_geo::distance(p, q);
                if d <= r && meilleur.is_none_or(|(dm, im)| d.total_cmp(&dm).then(nid.cmp(&im)).is_lt()) {
                    meilleur = Some((d, nid));
                }
            });
            match meilleur {
                Some((_, nid)) => {
                    feux.entry(nid).or_default().push(*fid);
                    self.g.bilan.feux_rattaches += 1;
                }
                None => self.g.bilan.feux_orphelins += 1,
            }
        }
        Ok(feux)
    }

    /// Priorité de chaque bras (ordre de `tries`) et nombre de phases des feux, dans l'ordre de la spec : feux,
    /// rond-point, nœud de 1 ou 2 bras, règle du nœud, classe.
    fn priorites(
        &self,
        e: &Entrees<'_>,
        tries: &[BrasOriente],
        rond_point: bool,
        regle: Option<RegleNoeud>,
        feux: bool,
    ) -> (Vec<Priorite>, u8) {
        let n = tries.len();
        if feux {
            // Les bras à peu près opposés (écart de plus de 135°) ont la même phase.
            let mut phases: Vec<Option<u8>> = vec![None; n];
            let mut nb = 0u8;
            for i in 0..n {
                if phases[i].is_some() {
                    continue;
                }
                for j in i..n {
                    let (a, b) = (tries[i].direction, tries[j].direction);
                    if phases[j].is_none() && (j == i || a[0] * b[0] + a[1] * b[1] < -FRAC_1_SQRT_2) {
                        phases[j] = Some(nb);
                    }
                }
                nb = nb.saturating_add(1);
            }
            let priorites = phases
                .into_iter()
                .map(|p| Priorite::Feu {
                    phase: p.unwrap_or(0),
                })
                .collect();
            return (priorites, nb);
        }
        if rond_point {
            return (vec![Priorite::Cede; n], 0);
        }
        if n <= 2 {
            return (vec![Priorite::Prioritaire; n], 0);
        }
        let rangs: Vec<u8> = tries
            .iter()
            .map(|b| {
                e.reseau
                    .troncons
                    .get(&b.troncon)
                    .map_or(0, |t| self.regles.get(t.classe).rang)
            })
            .collect();
        let haut = rangs.iter().copied().max().unwrap_or(0);
        let nb_haut = rangs.iter().filter(|&&r| r == haut).count();
        if nb_haut == n && regle == Some(RegleNoeud::Stop) {
            return (vec![Priorite::Stop; n], 0);
        }
        let prioritaire = if nb_haut <= 2 {
            Priorite::Prioritaire
        } else {
            Priorite::PrioriteADroite
        };
        let bas = if regle == Some(RegleNoeud::Stop) {
            Priorite::Stop
        } else {
            Priorite::Cede
        };
        let priorites = rangs
            .iter()
            .map(|&r| if r == haut { prioritaire } else { bas })
            .collect();
        (priorites, 0)
    }

    /// Carrefour d'un nœud : priorités, puis mouvements de chaque bras entrant vers chaque bras sortant.
    fn carrefour(
        &mut self,
        e: &Entrees<'_>,
        nid: Id,
        tries: &[BrasOriente],
        feux: Vec<Id>,
    ) -> Result<(), String> {
        let Some(noeud) = e.reseau.noeuds.get(&nid) else {
            return Ok(());
        };
        let rond_point = noeud.rond_point_m;
        let (priorites, phases) =
            self.priorites(e, tries, rond_point.is_some(), noeud.regle, !feux.is_empty());
        let n = tries.len();
        for (i, bi) in tries.iter().enumerate() {
            let entrees = self.entrees(bi).to_vec();
            if entrees.is_empty() {
                continue;
            }
            let autre_sortie = tries
                .iter()
                .enumerate()
                .any(|(j, bj)| j != i && !self.sorties(bj).is_empty());
            for (j, bj) in tries.iter().enumerate() {
                let sorties = self.sorties(bj).to_vec();
                if sorties.is_empty() {
                    continue;
                }
                let genre = if j == i {
                    if autre_sortie && rond_point.is_none() {
                        continue;
                    }
                    GenreMouvement::DemiTour
                } else if n == 2 {
                    GenreMouvement::ToutDroit
                } else {
                    virage(bi.direction, bj.direction)
                };
                for (de, vers) in paires(genre, &entrees, &sorties) {
                    let (a, b) = (&self.g.voies[de as usize], &self.g.voies[vers as usize]);
                    let points = match rond_point {
                        Some(r) => arc(a, b, noeud.position, r),
                        None => bezier(a, b),
                    };
                    let longueur_m = points.windows(2).map(|w| distance3(w[0], w[1])).sum();
                    self.pousser_mouvement(Mouvement {
                        de,
                        vers,
                        noeud: nid,
                        genre,
                        priorite: priorites[i],
                        points,
                        longueur_m,
                    })?;
                }
            }
        }
        if n >= 3 {
            self.g.bilan.carrefours += 1;
        }
        let bras = tries
            .iter()
            .zip(&priorites)
            .map(|(b, &priorite)| BrasCirculation {
                troncon: b.troncon,
                depart: b.depart,
                direction: b.direction,
                priorite,
            })
            .collect();
        self.g.carrefours.insert(
            nid,
            CarrefourCirculation {
                noeud: nid,
                regle: noeud.regle,
                rond_point: rond_point.is_some(),
                bras,
                feux,
                phases,
            },
        );
        Ok(())
    }

    /// Index des segments des voies (voie la plus proche) et voies de chaque bloc.
    fn indexer(&mut self, e: &Entrees<'_>) -> Result<(), String> {
        let plafonds = self.plafonds();
        let max_blocs = self.limites.entrees_index;
        let mut entrees_blocs = 0usize;
        let bloc = |p: P2| {
            let i = |v: f64, o: f64, n: u32| {
                (((v - o) / e.cote_bloc_m).floor().max(0.0) as u32).min(n.saturating_sub(1))
            };
            BlocId {
                x: i(p[0], e.origine[0], e.nb_blocs.0),
                z: i(p[1], e.origine[1], e.nb_blocs.1),
            }
        };
        let g = &mut self.g;
        for (v, voie) in g.voies.iter().enumerate() {
            let v = v as u32;
            for (i, w) in voie.points.windows(2).enumerate() {
                let bas = [w[0][0].min(w[1][0]), w[0][2].min(w[1][2])];
                let haut = [w[0][0].max(w[1][0]), w[0][2].max(w[1][2])];
                g.grille
                    .ajouter(bas, haut, plafonds)
                    .map_err(|m| format!("segments des voies : {m}"))?;
                g.segments.push((v, i as u32));
                let (b0, b1) = (bloc(bas), bloc(haut));
                for z in b0.z..=b1.z {
                    for x in b0.x..=b1.x {
                        let liste = g.blocs.entry(BlocId { x, z }).or_default();
                        if liste.last() != Some(&v) {
                            liste.push(v);
                            entrees_blocs += 1;
                            if entrees_blocs > max_blocs {
                                return Err(format!("blocs des voies : plus de {max_blocs} entrées"));
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Listes d'adjacence et bilan.
    fn finir(self) -> GrapheCirculation {
        let mut g = self.g;
        let n = g.voies.len();
        g.sortants = Adjacence::construire(n, &g.mouvements, |m| m.de);
        g.entrants = Adjacence::construire(n, &g.mouvements, |m| m.vers);
        g.bilan.voies = n;
        g.bilan.mouvements = g.mouvements.len();
        g.bilan.voies_orphelines = (0..n as u32)
            .filter(|&v| g.sortants.de(v).is_empty() || g.entrants.de(v).is_empty())
            .count();
        g
    }
}

/// Virage d'un bras entrant (direction sortante `sortie_entree`) vers un bras sortant, sans trigonométrie : tout
/// droit si l'écart est d'au plus 45°, sinon droite ou gauche (Z vers le sud : produit vectoriel positif = droite).
fn virage(sortie_entree: P2, sortie: P2) -> GenreMouvement {
    let arrivee = [-sortie_entree[0], -sortie_entree[1]];
    if arrivee[0] * sortie[0] + arrivee[1] * sortie[1] >= FRAC_1_SQRT_2 {
        return GenreMouvement::ToutDroit;
    }
    if arrivee[0] * sortie[1] - arrivee[1] * sortie[0] > 0.0 {
        GenreMouvement::Droite
    } else {
        GenreMouvement::Gauche
    }
}

/// Voies reliées par un mouvement : droite = rang 0 → rang 0 ; gauche = dernier rang → dernier rang ; tout droit et
/// demi-tour = rang `k` → rang `k`, pour `k` jusqu'au plus grand des deux nombres de voies, ramené au dernier rang de
/// chaque côté : chaque voie entrante a une sortie et chaque voie sortante une entrée (pas de voie orpheline quand
/// le nombre de voies change, ni au bout d'une impasse à plusieurs voies).
fn paires(genre: GenreMouvement, entrees: &[u32], sorties: &[u32]) -> Vec<(u32, u32)> {
    let (ne, ns) = (entrees.len(), sorties.len());
    if ne == 0 || ns == 0 {
        return Vec::new();
    }
    match genre {
        GenreMouvement::Droite => vec![(entrees[0], sorties[0])],
        GenreMouvement::Gauche => vec![(entrees[ne - 1], sorties[ns - 1])],
        GenreMouvement::ToutDroit | GenreMouvement::DemiTour => (0..ne.max(ns))
            .map(|k| (entrees[k.min(ne - 1)], sorties[k.min(ns - 1)]))
            .collect(),
    }
}

/// Bouts d'un mouvement : fin de la voie entrante et sa direction, début de la voie sortante et sa direction.
fn bouts(a: &Voie, b: &Voie) -> ([f64; 3], P2, [f64; 3], P2) {
    let n = a.points.len();
    let p0 = a.points[n - 1];
    let p3 = b.points[0];
    let t0 = direction(plan(a.points[n - 2]), plan(p0)).unwrap_or_default();
    let t1 = direction(plan(p3), plan(b.points[1])).unwrap_or_default();
    (p0, t0, p3, t1)
}

/// Courbe de Bézier cubique tangente aux deux voies (points de contrôle à 0,4 × la corde), Y linéaire.
fn bezier(a: &Voie, b: &Voie) -> Vec<[f64; 3]> {
    let (p0, t0, p3, t1) = bouts(a, b);
    let corde = mcf_geo::distance(plan(p0), plan(p3));
    let k = CONTROLE_BEZIER * corde;
    let c1 = [p0[0] + t0[0] * k, p0[2] + t0[1] * k];
    let c2 = [p3[0] - t1[0] * k, p3[2] - t1[1] * k];
    let m = ((corde / PAS_MOUVEMENT_M).ceil() as usize).clamp(POINTS_BEZIER.0 - 1, POINTS_BEZIER.1 - 1);
    (0..=m)
        .map(|i| {
            // Bouts exacts : la courbe touche les voies au bit près.
            if i == 0 {
                return p0;
            }
            if i == m {
                return p3;
            }
            let t = i as f64 / m as f64;
            let u = 1.0 - t;
            let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            [
                b0 * p0[0] + b1 * c1[0] + b2 * c2[0] + b3 * p3[0],
                p0[1] + (p3[1] - p0[1]) * t,
                b0 * p0[2] + b1 * c1[1] + b2 * c2[1] + b3 * p3[2],
            ]
        })
        .collect()
}

/// Arc de rond-point autour du centre, au milieu de l'anneau, dans le sens inverse des aiguilles d'une montre vu de
/// dessus, nord en haut (Z vers le sud : angle décroissant). Le rayon passe des bouts au milieu de l'anneau sans
/// saut ; Y linéaire.
fn arc(a: &Voie, b: &Voie, centre: P2, rayon_ilot: f64) -> Vec<[f64; 3]> {
    let (p0, _, p3, _) = bouts(a, b);
    let q0 = [p0[0] - centre[0], p0[2] - centre[1]];
    let q3 = [p3[0] - centre[0], p3[2] - centre[1]];
    let (r0, r3) = (
        (q0[0] * q0[0] + q0[1] * q0[1]).sqrt(),
        (q3[0] * q3[0] + q3[1] * q3[1]).sqrt(),
    );
    let milieu = (rayon_ilot + (r0 + r3) * 0.5) * 0.5;
    let a0 = libm::atan2(q0[1], q0[0]);
    let mut delta = libm::atan2(q3[1], q3[0]) - a0;
    if delta >= 0.0 {
        delta -= TAU;
    }
    let m = ((-delta * milieu / PAS_MOUVEMENT_M).ceil() as usize).clamp(POINTS_ARC.0 - 1, POINTS_ARC.1 - 1);
    (0..=m)
        .map(|i| {
            if i == 0 {
                return p0;
            }
            if i == m {
                return p3;
            }
            let t = i as f64 / m as f64;
            let angle = a0 + delta * t;
            let r = r0 + (r3 - r0) * t + (2.0 * milieu - r0 - r3) * 2.0 * t * (1.0 - t);
            [
                centre[0] + r * libm::cos(angle),
                p0[1] + (p3[1] - p0[1]) * t,
                centre[1] + r * libm::sin(angle),
            ]
        })
        .collect()
}

/// Abscisses 3D des points et longueur totale.
fn abscisses3(points: &[[f64; 3]]) -> (Vec<f64>, f64) {
    let mut s = 0.0;
    let mut v = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            s += distance3(points[i - 1], *p);
        }
        v.push(s);
    }
    (v, s)
}

/// Point de `[a, b]` le plus proche de `p` : paramètre dans [0 ; 1] et point.
fn projeter(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> (f64, [f64; 3]) {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1] + (p[2] - a[2]) * ab[2]) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (t, lerp3(a, b, t))
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Point dans le plan `(x, z)`.
fn plan(p: [f64; 3]) -> P2 {
    [p[0], p[2]]
}

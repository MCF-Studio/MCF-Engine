//! Graphe des piétons (B-07, `mcf/docs/mcf-monde.md`) : trottoirs des tronçons à trottoirs revêtus, coins de trottoir
//! aux carrefours, passages piétons. Dérivé du réseau, déterministe (ordre des `Id`, `libm`), borné contre une carte
//! piégée. Requêtes : plus court chemin (A*, borné) et destination tirée d'une graine.
//!
//! Règle de la chaussée : seules les arêtes [`GenreArete::Passage`] coupent une chaussée ; toute autre arête qui en
//! coupe une (à son niveau) est retirée et comptée dans [`BilanPietons`]. Aucune arête ne coupe un bâtiment.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap};
use std::f64::consts::TAU;

use crate::commun::{
    BrasOriente, Grille, PlafondsGrille, bras_des_noeuds, bras_tries, distance3, lerp, parcourir_ligne,
    splitmix64,
};

use mcf_carte::Id;
use mcf_carte::batiments::Batiment;
use mcf_carte::geometrie::GeoReseau;
use mcf_carte::relief::{AltitudesReseau, ProfilLong, Relief};
use mcf_carte::reseau::Reseau;
use mcf_carte::routes_peintes::a_trottoir;
use mcf_geo::{ClasseRoute, P2, TableProfils, polygone};

/// Pas maximal entre deux nœuds d'un trottoir (m, dans le plan) : les longs segments droits sont subdivisés pour que
/// le Y suive le profil en long.
pub const PAS_TROTTOIR_M: f64 = 10.0;
/// Écart d'altitude au-delà duquel une chaussée ne gêne pas une arête (pont au-dessus, route dessous) (m).
pub const MARGE_NIVEAU_M: f64 = 2.0;
/// Pas des arcs de coin (m).
const PAS_ARC_M: f64 = 2.0;
/// Points au plus par arc de coin.
const MAX_POINTS_ARC: usize = 64;
/// Longueur maximale d'un morceau de chaussée dans l'index (m) : un long quadrilatère droit est coupé, pour que son
/// rectangle englobant reste petit.
const MORCEAU_CHAUSSEE_M: f64 = 16.0;

/// Plafonds du graphe des piétons : au-delà, refus explicite à la construction du monde, jamais de troncature.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct LimitesPietons {
    /// Nœuds du graphe.
    pub noeuds: usize,
    /// Arêtes du graphe.
    pub aretes: usize,
    /// Somme des longueurs des arêtes (m).
    pub longueur_totale_m: f64,
    /// Entrées (case, polygone) des index du bâti et des chaussées.
    pub entrees_index: usize,
    /// Polygones de la liste « grands » (plus de 1 024 cases).
    pub grands_polygones: usize,
}

impl Default for LimitesPietons {
    fn default() -> Self {
        LimitesPietons {
            noeuds: 4_000_000,
            aretes: 8_000_000,
            longueur_totale_m: 40_000_000.0,
            entrees_index: 20_000_000,
            grands_polygones: 256,
        }
    }
}

/// Nature d'une arête.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GenreArete {
    /// Le long d'un trottoir.
    Trottoir,
    /// Coin de trottoir à un carrefour (corde, ou arc autour du centre).
    Coin,
    /// Passage piéton : la seule arête qui coupe une chaussée.
    Passage,
}

/// Arête du graphe, sans sens (on la parcourt dans les deux sens).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AretePieton {
    /// Premier bout (numéro de nœud).
    pub a: u32,
    /// Second bout.
    pub b: u32,
    /// Longueur 3D (m).
    pub longueur_m: f64,
    /// Nature.
    pub genre: GenreArete,
    /// Trottoir : tronçon longé ; passage : tronçon traversé ; coin : `None`.
    pub troncon: Option<Id>,
    /// Coin ou passage : nœud du réseau (carrefour) ; trottoir : `None`.
    pub carrefour: Option<Id>,
}

impl AretePieton {
    /// L'autre bout vu depuis `n` (`None` si `n` n'est pas un bout de l'arête).
    pub fn autre(&self, n: u32) -> Option<u32> {
        if n == self.a {
            Some(self.b)
        } else if n == self.b {
            Some(self.a)
        } else {
            None
        }
    }
}

/// Chemin trouvé par [`GraphePietons::chemin`].
#[derive(Debug, Clone, PartialEq)]
pub struct Chemin {
    /// Nœuds, du départ à l'arrivée compris.
    pub noeuds: Vec<u32>,
    /// Arêtes parcourues (une de moins que de nœuds).
    pub aretes: Vec<u32>,
    /// Longueur (m).
    pub longueur_m: f64,
}

/// Bilan de la construction (ce qui a été fait, ce qui a été retiré).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BilanPietons {
    /// Tronçons à trottoirs.
    pub trottoirs: usize,
    /// Coins posés.
    pub coins: usize,
    /// Dont coins en arc (la corde touchait une chaussée).
    pub coins_en_arc: usize,
    /// Passages posés.
    pub passages: usize,
    /// Arêtes retirées parce qu'elles coupaient un bâtiment.
    pub retirees_bati: usize,
    /// Arêtes retirées parce qu'elles coupaient une chaussée hors passage.
    pub retirees_chaussee: usize,
    /// Somme des longueurs des arêtes (m).
    pub longueur_totale_m: f64,
}

/// Graphe des piétons d'un monde. Les numéros de nœud et d'arête valent pour ce monde seulement (une retouche de la
/// carte les change) ; le serveur et le client ont les mêmes parce qu'ils lisent les mêmes fichiers.
#[derive(Debug, Clone, Default)]
pub struct GraphePietons {
    noeuds: Vec<[f64; 3]>,
    aretes: Vec<AretePieton>,
    /// Début des arêtes de chaque nœud dans `adjacence` (un de plus que de nœuds).
    debuts: Vec<u32>,
    adjacence: Vec<u32>,
    bilan: BilanPietons,
}

/// Données de la carte lues par la construction.
pub(crate) struct Entrees<'a> {
    pub(crate) reseau: &'a Reseau,
    pub(crate) geo: &'a GeoReseau,
    pub(crate) altitudes: &'a AltitudesReseau,
    pub(crate) profils: &'a TableProfils,
    pub(crate) batiments: &'a BTreeMap<Id, Batiment>,
    pub(crate) terrain: &'a Relief,
}

impl GraphePietons {
    /// Positions `[x, y, z]` des nœuds (m) ; l'indice est le numéro du nœud.
    pub fn noeuds(&self) -> &[[f64; 3]] {
        &self.noeuds
    }

    /// Arêtes ; l'indice est le numéro de l'arête.
    pub fn aretes(&self) -> &[AretePieton] {
        &self.aretes
    }

    /// Numéros des arêtes du nœud `n`, croissants (aucune si `n` est hors du graphe).
    pub fn aretes_de(&self, n: u32) -> impl Iterator<Item = u32> + '_ {
        self.voisines(n).iter().copied()
    }

    /// Bilan de la construction.
    pub fn bilan(&self) -> &BilanPietons {
        &self.bilan
    }

    fn voisines(&self, n: u32) -> &[u32] {
        let n = n as usize;
        match (self.debuts.get(n), self.debuts.get(n + 1)) {
            (Some(&a), Some(&b)) => self.adjacence.get(a as usize..b as usize).unwrap_or(&[]),
            _ => &[],
        }
    }

    /// Plus court chemin de `de` à `vers` (A*, heuristique : distance 3D). `None` si un numéro est hors du graphe ou
    /// si aucun chemin ne fait au plus `longueur_max_m` : le coût d'un appel est borné par cette longueur.
    pub fn chemin(&self, de: u32, vers: u32, longueur_max_m: f64) -> Option<Chemin> {
        let n = self.noeuds.len();
        if de as usize >= n || vers as usize >= n || longueur_max_m.is_nan() || longueur_max_m < 0.0 {
            return None;
        }
        let cible = self.noeuds[vers as usize];
        let h = |i: u32| distance3(self.noeuds[i as usize], cible);
        // Nœud → (longueur depuis le départ, arête d'arrivée ; `u32::MAX` au départ).
        let mut meilleurs: HashMap<u32, (f64, u32)> = HashMap::new();
        let mut tas = BinaryHeap::new();
        meilleurs.insert(de, (0.0, u32::MAX));
        tas.push(Etat {
            cle: h(de),
            noeud: de,
        });
        while let Some(Etat { cle, noeud }) = tas.pop() {
            let Some(&(g, _)) = meilleurs.get(&noeud) else {
                continue;
            };
            if cle > g + h(noeud) {
                continue; // entrée périmée : un chemin plus court a été trouvé depuis
            }
            if noeud == vers {
                return Some(self.reconstruire(&meilleurs, de, vers, g));
            }
            for &ia in self.voisines(noeud) {
                let a = &self.aretes[ia as usize];
                let Some(v) = a.autre(noeud) else {
                    continue;
                };
                let gv = g + a.longueur_m;
                let fv = gv + h(v);
                if fv.is_nan() || fv > longueur_max_m || meilleurs.get(&v).is_some_and(|&(gm, _)| gm <= gv) {
                    continue;
                }
                meilleurs.insert(v, (gv, ia));
                tas.push(Etat { cle: fv, noeud: v });
            }
        }
        None
    }

    fn reconstruire(
        &self,
        meilleurs: &HashMap<u32, (f64, u32)>,
        de: u32,
        vers: u32,
        longueur_m: f64,
    ) -> Chemin {
        let mut noeuds = vec![vers];
        let mut aretes = Vec::new();
        let mut n = vers;
        while n != de && aretes.len() <= self.aretes.len() {
            let Some(&(_, ia)) = meilleurs.get(&n) else {
                break;
            };
            let Some(p) = self.aretes.get(ia as usize).and_then(|a| a.autre(n)) else {
                break;
            };
            aretes.push(ia);
            noeuds.push(p);
            n = p;
        }
        noeuds.reverse();
        aretes.reverse();
        Chemin {
            noeuds,
            aretes,
            longueur_m,
        }
    }

    /// Destination tirée de `graine` parmi les nœuds à au plus `rayon_m` de chemin de `depart` (départ exclu), triés
    /// par numéro ; choix par SplitMix64. Même monde, même départ, même graine, même rayon → même destination.
    /// `None` si `depart` est hors du graphe ou si aucun autre nœud n'est dans le rayon.
    pub fn destination(&self, depart: u32, graine: u64, rayon_m: f64) -> Option<u32> {
        if depart as usize >= self.noeuds.len() || rayon_m.is_nan() || rayon_m < 0.0 {
            return None;
        }
        let mut atteints: HashMap<u32, f64> = HashMap::new();
        let mut fixes: Vec<u32> = Vec::new();
        let mut tas = BinaryHeap::new();
        atteints.insert(depart, 0.0);
        tas.push(Etat {
            cle: 0.0,
            noeud: depart,
        });
        while let Some(Etat { cle, noeud }) = tas.pop() {
            if atteints.get(&noeud).is_some_and(|&g| cle > g) {
                continue;
            }
            fixes.push(noeud);
            for &ia in self.voisines(noeud) {
                let a = &self.aretes[ia as usize];
                let Some(v) = a.autre(noeud) else {
                    continue;
                };
                let gv = cle + a.longueur_m;
                if gv.is_nan() || gv > rayon_m || atteints.get(&v).is_some_and(|&g| g <= gv) {
                    continue;
                }
                atteints.insert(v, gv);
                tas.push(Etat { cle: gv, noeud: v });
            }
        }
        fixes.retain(|&n| n != depart);
        fixes.sort_unstable();
        fixes.dedup();
        if fixes.is_empty() {
            return None;
        }
        let k = (splitmix64(graine) % fixes.len() as u64) as usize;
        fixes.get(k).copied()
    }

    /// Construit le graphe d'une carte. Refus explicite (message) si un plafond de `limites` est dépassé.
    pub(crate) fn construire(e: &Entrees<'_>, limites: &LimitesPietons) -> Result<Self, String> {
        let mut c = Constructeur {
            limites,
            noeuds: Vec::new(),
            aretes: Vec::new(),
            bilan: BilanPietons::default(),
            bati: IndexPolygones::default(),
            chaussee: IndexPolygones::default(),
        };
        let bras = bras_des_noeuds(e.reseau, e.geo);
        c.indexer(e, &bras)?;

        // Trottoirs : bouts[(tronçon, départ ?)] = [nœud du trottoir de gauche, nœud du trottoir de droite].
        let mut bouts: BTreeMap<(Id, bool), [u32; 2]> = BTreeMap::new();
        for (id, g) in &e.geo.troncons {
            let profil = e.profils.get(g.classe);
            let abscisses = g.abscisses_rognees();
            if !a_trottoir(profil) || g.axe_rogne.len() < 2 || abscisses.len() < 2 {
                continue;
            }
            c.bilan.trottoirs += 1;
            let s = (profil.chaussee_m + profil.cote_m) * 0.5;
            let profil_long = e.altitudes.troncons.get(id);
            let mut extremites = [[0u32; 2]; 2];
            for (k, d) in [s, -s].into_iter().enumerate() {
                let ligne = mcf_geo::decaler(&g.axe_rogne, d);
                let (premier, dernier) = c.chaine(&ligne, &abscisses, profil_long, e.terrain, *id)?;
                extremites[0][k] = premier;
                extremites[1][k] = dernier;
            }
            bouts.insert((*id, true), extremites[0]);
            bouts.insert((*id, false), extremites[1]);
        }

        // Coins et passages, nœud par nœud du réseau.
        for (nid, liste) in &bras {
            let Some(gn) = e.geo.noeuds.get(nid) else {
                continue;
            };
            let rond_point = e.reseau.noeuds.get(nid).is_some_and(|n| n.rond_point_m.is_some());
            // Bas : côté des angles décroissants ; haut : côté des angles croissants (produit vectoriel > 0).
            let tries: Vec<BrasTrie> = bras_tries(liste, e.geo)
                .into_iter()
                .map(|b| BrasTrie {
                    bouts: bouts_du_bras(&b, &bouts, &c.noeuds, e.geo),
                    bras: b,
                })
                .collect();
            let n = tries.len();
            if n >= 2 {
                for (k, bi) in tries.iter().enumerate() {
                    if let (Some((_, haut)), Some((bas, _))) = (bi.bouts, tries[(k + 1) % n].bouts) {
                        c.coin(haut, bas, gn.position, *nid)?;
                    }
                }
            }
            if n >= 3 || n == 1 || rond_point {
                for b in &tries {
                    if let Some((bas, haut)) = b.bouts
                        && c.arete(bas, haut, GenreArete::Passage, Some(b.bras.troncon), Some(*nid))?
                    {
                        c.bilan.passages += 1;
                    }
                }
            }
        }
        Ok(c.finir())
    }
}

/// Bras d'un nœud du réseau, trié par angle de sa direction sortante, avec les bouts de ses trottoirs.
struct BrasTrie {
    bras: BrasOriente,
    /// `(bas, haut)` : bouts des deux trottoirs à cette extrémité (`None` : bras sans trottoir).
    bouts: Option<(u32, u32)>,
}

/// `(bas, haut)` du bras : bouts de ses trottoirs, le bas du côté des angles décroissants.
fn bouts_du_bras(
    b: &BrasOriente,
    bouts: &BTreeMap<(Id, bool), [u32; 2]>,
    noeuds: &[[f64; 3]],
    geo: &GeoReseau,
) -> Option<(u32, u32)> {
    let &[gauche, droite] = bouts.get(&(b.troncon, b.depart))?;
    let origine = *geo.troncons.get(&b.troncon)?.axe_rogne.get(b.bout)?;
    let p = noeuds[gauche as usize];
    let q = [p[0] - origine[0], p[2] - origine[1]];
    let o = b.direction;
    Some(if o[0] * q[1] - o[1] * q[0] > 0.0 {
        (droite, gauche)
    } else {
        (gauche, droite)
    })
}

/// Ce qui empêche une arête.
enum Obstacle {
    Bati,
    Chaussee,
}

struct Constructeur<'a> {
    limites: &'a LimitesPietons,
    noeuds: Vec<[f64; 3]>,
    aretes: Vec<AretePieton>,
    bilan: BilanPietons,
    bati: IndexPolygones,
    chaussee: IndexPolygones,
}

impl Constructeur<'_> {
    /// Index du bâti (empreintes, en 2D) et des chaussées (tronçons hors sentiers, carrefours), avec leur niveau.
    fn indexer(&mut self, e: &Entrees<'_>, bras: &BTreeMap<Id, Vec<(Id, bool)>>) -> Result<(), String> {
        for b in e.batiments.values() {
            self.bati.ajouter(
                b.empreinte.clone(),
                [f64::NEG_INFINITY, f64::INFINITY],
                self.limites,
            )?;
        }
        for (id, g) in &e.geo.troncons {
            if g.classe == ClasseRoute::Sentier {
                continue;
            }
            let Some(bande) = g.bandes.first() else {
                continue;
            };
            let abscisses = g.abscisses_rognees();
            let profil = e.altitudes.troncons.get(id);
            let n = bande.gauche.len().min(bande.droite.len()).min(abscisses.len());
            for i in 0..n.saturating_sub(1) {
                let (g0, g1) = (bande.gauche[i], bande.gauche[i + 1]);
                let (d0, d1) = (bande.droite[i], bande.droite[i + 1]);
                let l = mcf_geo::distance(g0, g1).max(mcf_geo::distance(d0, d1));
                let m = ((l / MORCEAU_CHAUSSEE_M).ceil() as usize).clamp(1, 4096);
                for k in 0..m {
                    let (t0, t1) = (k as f64 / m as f64, (k + 1) as f64 / m as f64);
                    let poly = vec![
                        lerp(g0, g1, t0),
                        lerp(d0, d1, t0),
                        lerp(d0, d1, t1),
                        lerp(g0, g1, t1),
                    ];
                    let (a0, a1) = (
                        abscisses[i] + (abscisses[i + 1] - abscisses[i]) * t0,
                        abscisses[i] + (abscisses[i + 1] - abscisses[i]) * t1,
                    );
                    let niveau =
                        profil.map_or([f64::NEG_INFINITY, f64::INFINITY], |p| niveaux_profil(p, a0, a1));
                    self.chaussee.ajouter(poly, niveau, self.limites)?;
                }
            }
        }
        for (nid, liste) in bras {
            let Some(gn) = e.geo.noeuds.get(nid) else {
                continue;
            };
            let sentiers = liste.iter().all(|(t, _)| {
                e.geo
                    .troncons
                    .get(t)
                    .is_none_or(|g| g.classe == ClasseRoute::Sentier)
            });
            if gn.carrefour.chaussee.len() < 3 || sentiers {
                continue;
            }
            let niveau = e
                .altitudes
                .plans
                .get(nid)
                .map_or([f64::NEG_INFINITY, f64::INFINITY], |plan| {
                    gn.carrefour
                        .chaussee
                        .iter()
                        .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], &p| {
                            let h = plan.altitude(p);
                            [lo.min(h), hi.max(h)]
                        })
                });
            self.chaussee
                .ajouter(gn.carrefour.chaussee.clone(), niveau, self.limites)?;
        }
        Ok(())
    }

    fn noeud(&mut self, p: [f64; 3]) -> Result<u32, String> {
        let max = self.limites.noeuds.min(u32::MAX as usize);
        if self.noeuds.len() >= max {
            return Err(format!("plus de {max} nœuds"));
        }
        self.noeuds.push(p);
        Ok((self.noeuds.len() - 1) as u32)
    }

    /// Chaîne de nœuds le long d'une ligne de trottoir (points de `ligne` à l'abscisse `abscisses` de l'axe complet).
    /// Renvoie le premier et le dernier nœud.
    fn chaine(
        &mut self,
        ligne: &[P2],
        abscisses: &[f64],
        profil: Option<&ProfilLong>,
        terrain: &Relief,
        troncon: Id,
    ) -> Result<(u32, u32), String> {
        let mut bouts: Option<(u32, u32)> = None;
        parcourir_ligne(ligne, abscisses, profil, terrain, PAS_TROTTOIR_M, |p| {
            let suivant = self.noeud(p)?;
            bouts = Some(match bouts {
                None => (suivant, suivant),
                Some((premier, prec)) => {
                    self.arete(prec, suivant, GenreArete::Trottoir, Some(troncon), None)?;
                    (premier, suivant)
                }
            });
            Ok(())
        })?;
        bouts.ok_or_else(|| format!("trottoir vide (tronçon {troncon})"))
    }

    fn obstacle(&self, a: [f64; 3], b: [f64; 3], passage: bool) -> Option<Obstacle> {
        let (pa, pb) = ([a[0], a[2]], [b[0], b[2]]);
        let h = [a[1].min(b[1]), a[1].max(b[1])];
        if self.bati.coupe(pa, pb, h) {
            return Some(Obstacle::Bati);
        }
        (!passage && self.chaussee.coupe(pa, pb, h)).then_some(Obstacle::Chaussee)
    }

    fn compter(&mut self, o: Obstacle) {
        match o {
            Obstacle::Bati => self.bilan.retirees_bati += 1,
            Obstacle::Chaussee => self.bilan.retirees_chaussee += 1,
        }
    }

    /// Ajoute l'arête si rien ne l'empêche ; sinon la compte comme retirée et renvoie `false`.
    fn arete(
        &mut self,
        a: u32,
        b: u32,
        genre: GenreArete,
        troncon: Option<Id>,
        carrefour: Option<Id>,
    ) -> Result<bool, String> {
        let (pa, pb) = (self.noeuds[a as usize], self.noeuds[b as usize]);
        if let Some(o) = self.obstacle(pa, pb, genre == GenreArete::Passage) {
            self.compter(o);
            return Ok(false);
        }
        self.pousser(a, b, genre, troncon, carrefour)?;
        Ok(true)
    }

    fn pousser(
        &mut self,
        a: u32,
        b: u32,
        genre: GenreArete,
        troncon: Option<Id>,
        carrefour: Option<Id>,
    ) -> Result<(), String> {
        let max = self.limites.aretes.min(u32::MAX as usize / 2);
        if self.aretes.len() >= max {
            return Err(format!("plus de {max} arêtes"));
        }
        let longueur_m = distance3(self.noeuds[a as usize], self.noeuds[b as usize]);
        self.bilan.longueur_totale_m += longueur_m;
        let total = self.bilan.longueur_totale_m;
        if total.is_nan() || total > self.limites.longueur_totale_m {
            return Err(format!(
                "longueur totale au-delà de {} m",
                self.limites.longueur_totale_m
            ));
        }
        self.aretes.push(AretePieton {
            a,
            b,
            longueur_m,
            genre,
            troncon,
            carrefour,
        });
        Ok(())
    }

    /// Coin de trottoir de `a` à `b` autour du carrefour `centre` : la corde, sinon un arc dans le sens des angles
    /// croissants ; retiré (et compté) si les deux touchent un obstacle.
    fn coin(&mut self, a: u32, b: u32, centre: P2, carrefour: Id) -> Result<(), String> {
        let (pa, pb) = (self.noeuds[a as usize], self.noeuds[b as usize]);
        match self.obstacle(pa, pb, false) {
            None => {
                self.pousser(a, b, GenreArete::Coin, None, Some(carrefour))?;
                self.bilan.coins += 1;
                return Ok(());
            }
            Some(Obstacle::Bati) => {
                self.bilan.retirees_bati += 1;
                return Ok(());
            }
            Some(Obstacle::Chaussee) => {}
        }
        let qa = [pa[0] - centre[0], pa[2] - centre[1]];
        let qb = [pb[0] - centre[0], pb[2] - centre[1]];
        let (ra, rb) = (
            (qa[0] * qa[0] + qa[1] * qa[1]).sqrt(),
            (qb[0] * qb[0] + qb[1] * qb[1]).sqrt(),
        );
        let ta = libm::atan2(qa[1], qa[0]);
        let mut delta = libm::atan2(qb[1], qb[0]) - ta;
        if delta <= 0.0 {
            delta += TAU;
        }
        let m = ((delta * ra.max(rb) / PAS_ARC_M).ceil() as usize).clamp(2, MAX_POINTS_ARC);
        let mut points = Vec::with_capacity(m + 1);
        points.push(pa);
        for k in 1..m {
            let t = k as f64 / m as f64;
            let angle = ta + delta * t;
            let r = ra + (rb - ra) * t;
            points.push([
                centre[0] + r * libm::cos(angle),
                pa[1] + (pb[1] - pa[1]) * t,
                centre[1] + r * libm::sin(angle),
            ]);
        }
        points.push(pb);
        if let Some(o) = points.windows(2).find_map(|w| self.obstacle(w[0], w[1], false)) {
            self.compter(o);
            return Ok(());
        }
        let mut prec = a;
        for p in &points[1..m] {
            let n = self.noeud(*p)?;
            self.pousser(prec, n, GenreArete::Coin, None, Some(carrefour))?;
            prec = n;
        }
        self.pousser(prec, b, GenreArete::Coin, None, Some(carrefour))?;
        self.bilan.coins += 1;
        self.bilan.coins_en_arc += 1;
        Ok(())
    }

    /// Liste d'adjacence (arêtes de chaque nœud, par numéro croissant).
    fn finir(self) -> GraphePietons {
        let nb = self.noeuds.len();
        let mut debuts = vec![0u32; nb + 1];
        for a in &self.aretes {
            debuts[a.a as usize + 1] += 1;
            debuts[a.b as usize + 1] += 1;
        }
        for i in 0..nb {
            debuts[i + 1] += debuts[i];
        }
        let mut curseur = debuts.clone();
        let mut adjacence = vec![0u32; debuts[nb] as usize];
        for (i, a) in self.aretes.iter().enumerate() {
            for n in [a.a, a.b] {
                let k = &mut curseur[n as usize];
                adjacence[*k as usize] = i as u32;
                *k += 1;
            }
        }
        GraphePietons {
            noeuds: self.noeuds,
            aretes: self.aretes,
            debuts,
            adjacence,
            bilan: self.bilan,
        }
    }
}

/// Index en grille de polygones, avec leur intervalle d'altitude. Le numéro d'un polygone est celui de la grille.
#[derive(Default)]
struct IndexPolygones {
    grille: Grille,
    polygones: Vec<Vec<P2>>,
    niveaux: Vec<[f64; 2]>,
}

impl IndexPolygones {
    fn ajouter(&mut self, poly: Vec<P2>, niveau: [f64; 2], limites: &LimitesPietons) -> Result<(), String> {
        if poly.len() < 3 {
            return Ok(());
        }
        let (a, b) = polygone::englobant(&poly);
        let plafonds = PlafondsGrille {
            entrees: limites.entrees_index,
            grands: limites.grands_polygones,
        };
        self.grille
            .ajouter(a, b, plafonds)
            .map_err(|e| format!("polygones : {e}"))?;
        self.polygones.push(poly);
        self.niveaux.push(niveau);
        Ok(())
    }

    /// Le segment `[a, b]` (altitudes de `h[0]` à `h[1]`) coupe-t-il un polygone de l'index, à son niveau ?
    fn coupe(&self, a: P2, b: P2, h: [f64; 2]) -> bool {
        let bas = [a[0].min(b[0]), a[1].min(b[1])];
        let haut = [a[0].max(b[0]), a[1].max(b[1])];
        self.grille.trouve(bas, haut, |i| {
            let i = i as usize;
            let [h0, h1] = self.niveaux[i];
            if h[1] < h0 - MARGE_NIVEAU_M || h[0] > h1 + MARGE_NIVEAU_M {
                return false;
            }
            segment_coupe_polygone(a, b, &self.polygones[i])
        })
    }
}

/// Le segment `[a, b]` entre-t-il dans le polygone (bout ou milieu dedans, ou côté coupé) ?
fn segment_coupe_polygone(a: P2, b: P2, poly: &[P2]) -> bool {
    let m = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    if polygone::contient(poly, a) || polygone::contient(poly, b) || polygone::contient(poly, m) {
        return true;
    }
    let n = poly.len();
    (0..n).any(|i| polygone::segments_se_coupent(a, b, poly[i], poly[(i + 1) % n]))
}

/// Altitudes extrêmes du profil entre les abscisses `a0` et `a1`.
fn niveaux_profil(p: &ProfilLong, a0: f64, a1: f64) -> [f64; 2] {
    let (h0, h1) = (p.altitude(a0), p.altitude(a1));
    let (mut bas, mut haut) = (h0.min(h1), h0.max(h1));
    if p.pas > 0.0 && !p.h.is_empty() {
        let i0 = (a0.min(a1) / p.pas).ceil().max(0.0) as usize;
        let i1 = ((a0.max(a1) / p.pas).floor().max(0.0) as usize).min(p.h.len() - 1);
        for &h in p.h.get(i0..=i1).unwrap_or(&[]) {
            bas = bas.min(h);
            haut = haut.max(h);
        }
    }
    [bas, haut]
}

/// Entrée du tas des recherches : la plus petite clé sort la première, puis le plus petit numéro de nœud.
#[derive(Clone, Copy)]
struct Etat {
    cle: f64,
    noeud: u32,
}

impl Ord for Etat {
    fn cmp(&self, autre: &Self) -> Ordering {
        autre
            .cle
            .total_cmp(&self.cle)
            .then_with(|| autre.noeud.cmp(&self.noeud))
    }
}

impl PartialOrd for Etat {
    fn partial_cmp(&self, autre: &Self) -> Option<Ordering> {
        Some(self.cmp(autre))
    }
}

impl PartialEq for Etat {
    fn eq(&self, autre: &Self) -> bool {
        self.cmp(autre) == Ordering::Equal
    }
}

impl Eq for Etat {}

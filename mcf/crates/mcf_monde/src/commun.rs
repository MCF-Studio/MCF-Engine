//! Outils communs aux graphes des piétons (B-07) et de la circulation (B-06) : bras des nœuds triés par angle,
//! points d'une ligne avec leur Y, index en grille d'éléments englobés, petites fonctions de géométrie.
//!
//! Déterminisme : seulement `+ − × / sqrt` et `libm` ; les tables de hachage servent à lire, jamais à parcourir.

use std::collections::{BTreeMap, HashMap};

use mcf_carte::Id;
use mcf_carte::geometrie::GeoReseau;
use mcf_carte::relief::{ProfilLong, Relief};
use mcf_carte::reseau::Reseau;
use mcf_geo::P2;

/// Côté d'une case des index en grille (m).
pub(crate) const CELLULE_M: f64 = 32.0;
/// Au-delà de ce nombre de cases, un élément va dans la liste « grands », testée à chaque requête.
pub(crate) const MAX_CASES_PAR_ELEMENT: u128 = 1024;
/// Distance sous laquelle deux points successifs d'une ligne sont confondus (m).
pub(crate) const CONFONDUS_M: f64 = 0.01;

/// Bras de chaque nœud du réseau : (tronçon, départ ?), dans l'ordre des tronçons. Seuls les tronçons dont l'axe
/// rogné a au moins deux points comptent.
pub(crate) fn bras_des_noeuds(reseau: &Reseau, geo: &GeoReseau) -> BTreeMap<Id, Vec<(Id, bool)>> {
    let mut bras: BTreeMap<Id, Vec<(Id, bool)>> = BTreeMap::new();
    for (id, t) in &reseau.troncons {
        if geo.troncons.get(id).is_some_and(|g| g.axe_rogne.len() >= 2) {
            bras.entry(t.de).or_default().push((*id, true));
            bras.entry(t.vers).or_default().push((*id, false));
        }
    }
    bras
}

/// Bras d'un nœud avec sa direction sortante (unitaire, dans le plan) et son angle.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BrasOriente {
    pub(crate) troncon: Id,
    pub(crate) depart: bool,
    /// Indice, dans `axe_rogne`, du bout du tronçon au nœud.
    pub(crate) bout: usize,
    pub(crate) direction: P2,
    pub(crate) angle: f64,
}

/// Bras d'un nœud triés par angle de leur direction sortante (`libm::atan2`), puis par `Id` du tronçon, puis
/// départ avant arrivée. Un bras sans direction (axe dégénéré) est ignoré.
pub(crate) fn bras_tries(liste: &[(Id, bool)], geo: &GeoReseau) -> Vec<BrasOriente> {
    let mut tries: Vec<BrasOriente> = liste
        .iter()
        .filter_map(|&(troncon, depart)| {
            let axe = &geo.troncons.get(&troncon)?.axe_rogne;
            if axe.len() < 2 {
                return None;
            }
            let (i, j) = if depart {
                (0, 1)
            } else {
                (axe.len() - 1, axe.len() - 2)
            };
            let o = direction(axe[i], axe[j])?;
            Some(BrasOriente {
                troncon,
                depart,
                bout: i,
                direction: o,
                angle: libm::atan2(o[1], o[0]),
            })
        })
        .collect();
    tries.sort_by(|a, b| {
        a.angle
            .total_cmp(&b.angle)
            .then(a.troncon.cmp(&b.troncon))
            .then(a.depart.cmp(&b.depart))
    });
    tries
}

/// Parcourt une ligne (points de `ligne` à l'abscisse `abscisses` de l'axe complet du tronçon) et donne ses points
/// 3D à `f`, dans l'ordre : le premier point, puis au plus tous les `pas` mètres (les longs segments sont
/// subdivisés pour que le Y suive le profil en long). Y = profil en long + dévers, sinon hauteur du terrain.
/// Les points confondus avec le précédent sont sautés. La première erreur de `f` arrête le parcours.
pub(crate) fn parcourir_ligne(
    ligne: &[P2],
    abscisses: &[f64],
    profil: Option<&ProfilLong>,
    terrain: &Relief,
    pas: f64,
    mut f: impl FnMut([f64; 3]) -> Result<(), String>,
) -> Result<(), String> {
    let y = |p: P2, a: f64| match profil {
        Some(pl) => pl.altitude(a) + pl.devers(p),
        None => terrain.hauteur_maillage(p),
    };
    let n = ligne.len().min(abscisses.len());
    if n == 0 {
        return Ok(());
    }
    f(point3(ligne[0], y(ligne[0], abscisses[0])))?;
    for i in 0..n - 1 {
        let (p0, p1) = (ligne[i], ligne[i + 1]);
        let l = mcf_geo::distance(p0, p1);
        if l.is_nan() || l < CONFONDUS_M {
            continue;
        }
        let m = ((l / pas).ceil() as usize).clamp(1, 1 << 20);
        for k in 1..=m {
            let t = k as f64 / m as f64;
            let p = lerp(p0, p1, t);
            let a = abscisses[i] + (abscisses[i + 1] - abscisses[i]) * t;
            f(point3(p, y(p, a)))?;
        }
    }
    Ok(())
}

/// Plafonds d'un index en grille.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PlafondsGrille {
    /// Entrées (case, élément) au plus.
    pub(crate) entrees: usize,
    /// Éléments de la liste « grands » au plus.
    pub(crate) grands: usize,
}

/// Index en grille d'éléments décrits par leur rectangle englobant. Les cases servent à lire, jamais à parcourir :
/// le résultat d'une requête ne dépend pas de l'ordre des cases.
#[derive(Debug, Clone, Default)]
pub(crate) struct Grille {
    bornes: Vec<[P2; 2]>,
    cases: HashMap<(i64, i64), Vec<u32>>,
    grands: Vec<u32>,
    entrees: usize,
}

pub(crate) fn case(p: P2) -> (i64, i64) {
    (
        (p[0] / CELLULE_M).floor() as i64,
        (p[1] / CELLULE_M).floor() as i64,
    )
}

pub(crate) fn nb_cases(c0: (i64, i64), c1: (i64, i64)) -> u128 {
    let nx = (i128::from(c1.0) - i128::from(c0.0) + 1).max(0) as u128;
    let nz = (i128::from(c1.1) - i128::from(c0.1) + 1).max(0) as u128;
    nx * nz
}

impl Grille {
    /// Nombre d'éléments.
    pub(crate) fn len(&self) -> usize {
        self.bornes.len()
    }

    /// Rectangle englobant de l'élément `i`.
    pub(crate) fn bornes(&self, i: u32) -> [P2; 2] {
        self.bornes[i as usize]
    }

    /// Ajoute un élément de rectangle `[bas, haut]` ; renvoie son numéro. Refus si une coordonnée n'est pas finie
    /// ou si un plafond est dépassé.
    pub(crate) fn ajouter(&mut self, bas: P2, haut: P2, plafonds: PlafondsGrille) -> Result<u32, String> {
        if ![bas[0], bas[1], haut[0], haut[1]].iter().all(|v| v.is_finite()) {
            return Err("élément aux coordonnées non finies".into());
        }
        if self.bornes.len() >= u32::MAX as usize {
            return Err("index plein".into());
        }
        let i = self.bornes.len() as u32;
        let (c0, c1) = (case(bas), case(haut));
        let nb = nb_cases(c0, c1);
        if nb > MAX_CASES_PAR_ELEMENT {
            if self.grands.len() >= plafonds.grands {
                return Err(format!(
                    "plus de {} grands éléments dans l'index",
                    plafonds.grands
                ));
            }
            self.grands.push(i);
        } else {
            self.entrees += nb as usize;
            if self.entrees > plafonds.entrees {
                return Err(format!("index : plus de {} entrées", plafonds.entrees));
            }
            for x in c0.0..=c1.0 {
                for z in c0.1..=c1.1 {
                    self.cases.entry((x, z)).or_default().push(i);
                }
            }
        }
        self.bornes.push([bas, haut]);
        Ok(i)
    }

    /// Un élément dont le rectangle touche `[bas, haut]` vérifie-t-il `teste` ? Les éléments des cases touchées et
    /// les grands sont proposés (un élément peut l'être plusieurs fois) ; leur rectangle est vérifié avant `teste`.
    pub(crate) fn trouve(&self, bas: P2, haut: P2, mut teste: impl FnMut(u32) -> bool) -> bool {
        let mut filtre = |i: u32| -> bool {
            let [pa, pb] = self.bornes[i as usize];
            if pb[0] < bas[0] || pa[0] > haut[0] || pb[1] < bas[1] || pa[1] > haut[1] {
                return false;
            }
            teste(i)
        };
        if self.grands.iter().any(|&i| filtre(i)) {
            return true;
        }
        let (c0, c1) = (case(bas), case(haut));
        if nb_cases(c0, c1) > MAX_CASES_PAR_ELEMENT {
            return (0..self.bornes.len() as u32).any(filtre);
        }
        for x in c0.0..=c1.0 {
            for z in c0.1..=c1.1 {
                if let Some(v) = self.cases.get(&(x, z))
                    && v.iter().any(|&i| filtre(i))
                {
                    return true;
                }
            }
        }
        false
    }

    /// Donne à `f` chaque élément dont le rectangle touche `[bas, haut]` (un élément peut venir plusieurs fois).
    pub(crate) fn pour_chaque(&self, bas: P2, haut: P2, mut f: impl FnMut(u32)) {
        self.trouve(bas, haut, |i| {
            f(i);
            false
        });
    }
}

/// Direction unitaire de `a` vers `b` (`None` si les points sont confondus).
pub(crate) fn direction(a: P2, b: P2) -> Option<P2> {
    let l = mcf_geo::distance(a, b);
    (l > 1e-9).then(|| [(b[0] - a[0]) / l, (b[1] - a[1]) / l])
}

pub(crate) fn lerp(a: P2, b: P2, t: f64) -> P2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

pub(crate) fn point3(p: P2, y: f64) -> [f64; 3] {
    [p[0], y, p[1]]
}

/// Distance 3D. Seulement `- × + sqrt` : mêmes bits sous Windows et Linux.
pub(crate) fn distance3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (dx, dy, dz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// SplitMix64 : un tirage déterministe par graine.
pub(crate) fn splitmix64(graine: u64) -> u64 {
    let mut z = graine.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

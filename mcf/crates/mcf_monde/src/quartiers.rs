//! Quartiers et zones typées (besoin B-08 du jeu) : famille et densité en un point (ambiance, PNJ), zones de jeu
//! (port, zone de pêche…) avec type et propriétés bornées. Index en grille : une requête ne parcourt que les
//! quartiers d'une cellule.

use std::collections::BTreeMap;

use mcf_carte::ilots::{self, Ilot};
use mcf_carte::quartiers::Quartiers;
use mcf_carte::{Densite, Famille, Id};
use mcf_geo::{P2, polygone};

/// Côté d'une cellule de l'index des quartiers (m).
pub const CELLULE_QUARTIERS_M: f64 = 256.0;

/// D'où vient un quartier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrigineQuartier {
    /// Îlot du réseau affecté (le contour suit les axes des rues qui le bordent).
    Ilot,
    /// Zone dessinée librement (port, champs…), qui peut porter un type de jeu.
    ZoneLibre,
}

/// Un quartier du monde : contour, famille, densité, et pour une zone libre son type et ses propriétés.
#[derive(Debug, Clone, PartialEq)]
pub struct QuartierMonde {
    /// Identifiant stable (affectation ou zone de `quartiers.json`).
    pub id: Id,
    /// Origine.
    pub origine: OrigineQuartier,
    /// Famille (résidentiel, commerce…).
    pub famille: Famille,
    /// Densité.
    pub densite: Densite,
    /// Nom affiché (peut être vide).
    pub nom: String,
    /// Type de jeu d'une zone libre (vide : simple quartier). Toujours vide pour un îlot.
    pub genre: String,
    /// Propriétés de jeu d'une zone libre (bornes de `mcf_carte::paysage`). Toujours vides pour un îlot.
    pub proprietes: BTreeMap<String, String>,
    /// Contour `(x, z)` (m).
    pub contour: Vec<P2>,
    /// Coins minimal et maximal du contour.
    pub bornes: [P2; 2],
    aire: f64,
}

impl QuartierMonde {
    /// Le point est-il dans le contour ?
    pub fn contient(&self, p: P2) -> bool {
        p[0] >= self.bornes[0][0]
            && p[0] <= self.bornes[1][0]
            && p[1] >= self.bornes[0][1]
            && p[1] <= self.bornes[1][1]
            && polygone::contient(&self.contour, p)
    }

    /// Valeur d'une propriété.
    pub fn propriete(&self, cle: &str) -> Option<&str> {
        self.proprietes.get(cle).map(String::as_str)
    }
}

fn bornes(contour: &[P2]) -> [P2; 2] {
    let mut b = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for p in contour {
        for k in 0..2 {
            b[0][k] = b[0][k].min(p[k]);
            b[1][k] = b[1][k].max(p[k]);
        }
    }
    b
}

/// Quartiers indexés en grille.
#[derive(Debug, Default)]
pub(crate) struct IndexQuartiers {
    quartiers: Vec<QuartierMonde>,
    origine: P2,
    colonnes: usize,
    lignes: usize,
    cellules: Vec<Vec<u32>>,
}

impl IndexQuartiers {
    /// Construit l'index. Une affectation dont le repère n'est plus dans aucun îlot (réseau retouché) est ignorée,
    /// comme au lotissement de l'éditeur.
    pub(crate) fn construire(q: &Quartiers, ilots_: &[Ilot], bornes_carte: [P2; 2]) -> Self {
        let mut quartiers = Vec::with_capacity(q.affectations.len() + q.zones.len());
        for (id, a) in &q.affectations {
            let Some(ilot) = ilots::ilot_en(ilots_, a.repere) else {
                continue;
            };
            quartiers.push(QuartierMonde {
                id: *id,
                origine: OrigineQuartier::Ilot,
                famille: a.famille,
                densite: a.densite,
                nom: a.nom.clone(),
                genre: String::new(),
                proprietes: BTreeMap::new(),
                bornes: bornes(&ilot.contour),
                aire: polygone::aire(&ilot.contour),
                contour: ilot.contour.clone(),
            });
        }
        for (id, z) in &q.zones {
            if z.polygone.len() < 3 {
                continue;
            }
            quartiers.push(QuartierMonde {
                id: *id,
                origine: OrigineQuartier::ZoneLibre,
                famille: z.famille,
                densite: z.densite,
                nom: z.nom.clone(),
                genre: z.genre.clone(),
                proprietes: z.proprietes.clone(),
                bornes: bornes(&z.polygone),
                aire: polygone::aire(&z.polygone),
                contour: z.polygone.clone(),
            });
        }
        // Ordre stable : par identifiant.
        quartiers.sort_by_key(|x| x.id);
        let origine = bornes_carte[0];
        let cote = |k: usize| {
            (((bornes_carte[1][k] - bornes_carte[0][k]) / CELLULE_QUARTIERS_M).ceil() as usize).max(1)
        };
        let (colonnes, lignes) = (cote(0), cote(1));
        let mut index = Self {
            quartiers,
            origine,
            colonnes,
            lignes,
            cellules: vec![Vec::new(); colonnes * lignes],
        };
        for (i, x) in index.quartiers.iter().enumerate() {
            let ([c0, l0], [c1, l1]) = (index.cellule(x.bornes[0]), index.cellule(x.bornes[1]));
            for l in l0..=l1 {
                for c in c0..=c1 {
                    index.cellules[l * colonnes + c].push(i as u32);
                }
            }
        }
        index
    }

    /// Cellule (colonne, ligne) d'un point, ramenée dans la grille.
    fn cellule(&self, p: P2) -> [usize; 2] {
        let f = |v: f64, o: f64, n: usize| {
            let i = ((v - o) / CELLULE_QUARTIERS_M).floor();
            if i.is_nan() || i < 0.0 {
                0
            } else {
                (i as usize).min(n - 1)
            }
        };
        [
            f(p[0], self.origine[0], self.colonnes),
            f(p[1], self.origine[1], self.lignes),
        ]
    }

    fn candidats(&self, p: P2) -> impl Iterator<Item = &QuartierMonde> {
        let [c, l] = self.cellule(p);
        self.cellules[l * self.colonnes + c]
            .iter()
            .map(|i| &self.quartiers[*i as usize])
            .filter(move |x| x.contient(p))
    }

    /// Quartier le plus précis en `p` : le plus petit contour qui contient `p` (une zone libre dessinée dans un îlot
    /// l'emporte sur l'îlot) ; à aire égale, le plus petit identifiant.
    pub(crate) fn quartier_en(&self, p: P2) -> Option<&QuartierMonde> {
        self.candidats(p)
            .min_by(|a, b| a.aire.total_cmp(&b.aire).then(a.id.cmp(&b.id)))
    }

    /// Zones typées (zones libres avec un type) qui contiennent `p`, par identifiant croissant.
    pub(crate) fn zones_en(&self, p: P2) -> Vec<&QuartierMonde> {
        let mut v: Vec<&QuartierMonde> = self.candidats(p).filter(|x| !x.genre.is_empty()).collect();
        v.sort_by_key(|x| x.id);
        v
    }

    /// Zones typées dont le rectangle englobant touche le rectangle `[a, b]`, par identifiant croissant.
    pub(crate) fn zones_dans(&self, a: P2, b: P2) -> impl Iterator<Item = &QuartierMonde> {
        let (min, max) = ([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]);
        self.quartiers.iter().filter(move |x| {
            !x.genre.is_empty()
                && x.bornes[0][0] <= max[0]
                && x.bornes[1][0] >= min[0]
                && x.bornes[0][1] <= max[1]
                && x.bornes[1][1] >= min[1]
        })
    }

    /// Tous les quartiers, par identifiant croissant.
    pub(crate) fn tous(&self) -> &[QuartierMonde] {
        &self.quartiers
    }
}

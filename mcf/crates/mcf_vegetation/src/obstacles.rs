//! Exclusions automatiques : routes, bâtiments, eau (lus dans la carte), mer, sol dur, pente et altitude (terrain).

use std::collections::HashMap;

use crate::geometrie::{Boite, Polygone, distance_segment, verifier_point};
use crate::prereglage::Sorte;
use crate::zone::{Cellule, cellules_de};
use crate::{ErreurVegetation, Motif};

/// Marge autour d'une empreinte de bâtiment, en mètres.
pub const MARGE_BATIMENT_M: f32 = 2.0;
/// Plus grande marge de route (arbres), en mètres : sert à l'index des cellules.
const MARGE_ROUTE_MAX_M: f32 = 3.0;
/// Nombre maximal d'obstacles (routes + bâtiments + eaux).
pub const MAX_OBSTACLES: usize = 1_000_000;
/// Nombre maximal de cellules couvertes par un obstacle (32 × 32 km).
pub const MAX_CELLULES_PAR_OBSTACLE: usize = 250_000;
/// Nombre maximal d'entrées de l'index des cellules.
pub const MAX_ENTREES_INDEX: usize = 20_000_000;

/// Relief et nature du sol, fournis par la carte. L'implémentation doit être déterministe (même entrée, même
/// résultat sur toute machine) : par exemple une interpolation bilinéaire d'une grille de hauteurs.
pub trait Terrain {
    /// Altitude du sol, en mètres.
    fn altitude(&self, x: f32, z: f32) -> f32;
    /// Pente du sol, en tangente (1,0 = 45°).
    fn pente(&self, x: f32, z: f32) -> f32;
    /// Vrai si le sol est peint dur (bitume, béton, dalles, pavés, pierre de quai).
    fn sol_dur(&self, _x: f32, _z: f32) -> bool {
        false
    }
}

/// Terrain plat à altitude constante (essais, serveur sans relief).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainPlat {
    /// Altitude, en mètres.
    pub altitude_m: f32,
}

impl Terrain for TerrainPlat {
    fn altitude(&self, _x: f32, _z: f32) -> f32 {
        self.altitude_m
    }
    fn pente(&self, _x: f32, _z: f32) -> f32 {
        0.0
    }
}

/// Tronçon de route ou de chemin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Troncon {
    /// Début (X, Z), en mètres.
    pub a: [f32; 2],
    /// Fin (X, Z), en mètres.
    pub b: [f32; 2],
    /// Demi-largeur de l'emprise, en mètres.
    pub demi_largeur_m: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RefObstacle {
    Route(u32),
    Batiment(u32),
    Eau(u32),
}

/// Obstacles de la carte, rangés par cellule pour une lecture rapide.
#[derive(Debug, Clone, Default)]
pub struct Obstacles {
    routes: Vec<Troncon>,
    batiments: Vec<Polygone>,
    eaux: Vec<Polygone>,
    index: HashMap<Cellule, Vec<RefObstacle>>,
    entrees: usize,
    /// Niveau de la mer, en mètres : rien ne pousse plus bas.
    pub niveau_mer_m: f32,
}

impl Obstacles {
    /// Aucun obstacle, mer au niveau donné.
    pub fn new(niveau_mer_m: f32) -> Self {
        Self {
            niveau_mer_m,
            ..Default::default()
        }
    }

    fn total(&self) -> usize {
        self.routes.len() + self.batiments.len() + self.eaux.len()
    }

    fn indexer(&mut self, boite: Boite, r: RefObstacle) -> Result<(), ErreurVegetation> {
        if self.total() >= MAX_OBSTACLES {
            return Err(ErreurVegetation::TropDObstacles);
        }
        let a = Cellule::du_point_m(boite.min[0], boite.min[1]);
        let b = Cellule::du_point_m(boite.max[0], boite.max[1]);
        let n = (i64::from(b.x - a.x) + 1) * (i64::from(b.z - a.z) + 1);
        if n > MAX_CELLULES_PAR_OBSTACLE as i64 {
            return Err(ErreurVegetation::ObstacleTropGrand);
        }
        if self.entrees + n as usize > MAX_ENTREES_INDEX {
            return Err(ErreurVegetation::TropDObstacles);
        }
        for c in cellules_de(boite) {
            self.index.entry(c).or_default().push(r);
        }
        self.entrees += n as usize;
        Ok(())
    }

    /// Ajoute une route ou un chemin.
    pub fn ajouter_route(&mut self, t: Troncon) -> Result<(), ErreurVegetation> {
        verifier_point(t.a)?;
        verifier_point(t.b)?;
        if !(t.demi_largeur_m.is_finite() && (0.0..=100.0).contains(&t.demi_largeur_m)) {
            return Err(ErreurVegetation::Parametre {
                champ: "demi_largeur_m",
                valeur: t.demi_largeur_m,
            });
        }
        let boite = Boite::des_points(&[t.a, t.b]).agrandie(t.demi_largeur_m + MARGE_ROUTE_MAX_M);
        self.indexer(boite, RefObstacle::Route(self.routes.len() as u32))?;
        self.routes.push(t);
        Ok(())
    }

    /// Ajoute une empreinte de bâtiment (ou une parcelle qui a son propre préréglage).
    pub fn ajouter_batiment(&mut self, p: Polygone) -> Result<(), ErreurVegetation> {
        self.indexer(
            p.boite().agrandie(MARGE_BATIMENT_M),
            RefObstacle::Batiment(self.batiments.len() as u32),
        )?;
        self.batiments.push(p);
        Ok(())
    }

    /// Ajoute une surface d'eau (lac, rivière, entrée de grotte).
    pub fn ajouter_eau(&mut self, p: Polygone) -> Result<(), ErreurVegetation> {
        self.indexer(p.boite(), RefObstacle::Eau(self.eaux.len() as u32))?;
        self.eaux.push(p);
        Ok(())
    }

    /// Obstacles utiles aux points des cellules données.
    pub(crate) fn locaux(&self, cellules: impl Iterator<Item = Cellule>) -> ObstaclesLocaux<'_> {
        let mut refs: Vec<RefObstacle> = cellules
            .filter_map(|c| self.index.get(&c))
            .flatten()
            .copied()
            .collect();
        refs.sort_unstable();
        refs.dedup();
        let mut l = ObstaclesLocaux {
            routes: Vec::new(),
            batiments: Vec::new(),
            eaux: Vec::new(),
        };
        for r in refs {
            match r {
                RefObstacle::Route(i) => l.routes.push(&self.routes[i as usize]),
                RefObstacle::Batiment(i) => l.batiments.push(&self.batiments[i as usize]),
                RefObstacle::Eau(i) => l.eaux.push(&self.eaux[i as usize]),
            }
        }
        l
    }
}

/// Sous-ensemble des obstacles proches d'un bloc de cellules.
pub(crate) struct ObstaclesLocaux<'a> {
    routes: Vec<&'a Troncon>,
    batiments: Vec<&'a Polygone>,
    eaux: Vec<&'a Polygone>,
}

impl ObstaclesLocaux<'_> {
    /// Premier motif d'exclusion du point pour une plante de cette sorte.
    pub(crate) fn exclut(&self, p: [f32; 2], sorte: Sorte) -> Option<Motif> {
        let marge = sorte.marge_route_m();
        if self
            .routes
            .iter()
            .any(|t| distance_segment(p, t.a, t.b) < t.demi_largeur_m + marge)
        {
            return Some(Motif::Route);
        }
        if self.batiments.iter().any(|b| {
            b.boite().agrandie(MARGE_BATIMENT_M).contient(p)
                && (b.contient(p) || b.distance_bord(p) < MARGE_BATIMENT_M)
        }) {
            return Some(Motif::Batiment);
        }
        if self.eaux.iter().any(|e| e.contient(p)) {
            return Some(Motif::Eau);
        }
        None
    }
}

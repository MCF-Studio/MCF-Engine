//! Revêtement des routes (dessin routier de `mcf_carte`) indexé par cases, pour une requête en temps constant.

use std::collections::BTreeMap;

use mcf_carte::routes_peintes::{BLANC, DessinRoutes, TriangleRoute};
use mcf_geo::P2;

/// Côté d'une case de l'index (m).
pub const CELLULE_M: f64 = 32.0;

/// Triangles de chaussée et de carrefour, sans les marquages (une ligne peinte ne change pas la nature du sol).
#[derive(Debug, Default)]
pub(crate) struct IndexRoutes {
    origine: P2,
    dimensions: (usize, usize),
    triangles: Vec<TriangleRoute>,
    cases: BTreeMap<(usize, usize), Vec<usize>>,
}

impl IndexRoutes {
    /// Index du dessin `dessin` sur une carte de coin minimal `origine` et de taille `taille` (m).
    pub(crate) fn construire(dessin: DessinRoutes, origine: P2, taille: [f64; 2]) -> Self {
        let triangles: Vec<TriangleRoute> = dessin
            .triangles
            .into_iter()
            .filter(|t| t.surface != BLANC)
            .collect();
        let dimensions = (
            ((taille[0] / CELLULE_M).ceil() as usize).max(1),
            ((taille[1] / CELLULE_M).ceil() as usize).max(1),
        );
        let cases = DessinRoutes {
            triangles: triangles.clone(),
        }
        .tuiles(origine, CELLULE_M, dimensions);
        Self {
            origine,
            dimensions,
            triangles,
            cases,
        }
    }

    /// Code du revêtement routier sous `p` (triangle de plus haute priorité) ; `Some(0)` : îlot ou terre-plein
    /// (le terrain se voit) ; `None` : pas de route.
    pub(crate) fn surface(&self, p: P2) -> Option<u8> {
        let case = |v: f64, k: usize, n: usize| {
            let i = ((v - self.origine[k]) / CELLULE_M).floor();
            (i >= 0.0 && (i as usize) < n).then_some(i as usize)
        };
        let cle = (
            case(p[0], 0, self.dimensions.0)?,
            case(p[1], 1, self.dimensions.1)?,
        );
        self.cases
            .get(&cle)?
            .iter()
            .map(|&i| &self.triangles[i])
            .filter(|t| t.contient(p))
            .max_by_key(|t| t.priorite)
            .map(|t| t.surface)
    }

    /// Nombre de triangles indexés.
    pub(crate) fn nb_triangles(&self) -> usize {
        self.triangles.len()
    }
}

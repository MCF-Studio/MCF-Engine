//! Plans d'eau : mer (niveau de la carte) et rivières (profil de l'eau le long de l'axe).

use mcf_carte::Id;
use mcf_carte::paysage::ProfilRiviere;
use mcf_geo::P2;

/// Origine d'un plan d'eau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenreEau {
    /// Mer (niveau d'eau de la carte, partout où le sol est plus bas).
    Mer,
    /// Rivière de la carte.
    Riviere(Id),
}

/// Eau au-dessus d'un point du sol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eau {
    /// Mer ou rivière.
    pub genre: GenreEau,
    /// Altitude de la surface (m).
    pub niveau: f64,
    /// Hauteur d'eau au-dessus du sol (m, > 0).
    pub profondeur: f64,
}

/// Rivière prête aux requêtes.
#[derive(Debug, Clone)]
pub(crate) struct RiviereMonde {
    pub(crate) id: Id,
    axe: Vec<P2>,
    eau: Vec<f64>,
    demi_largeur: f64,
    englobant: [P2; 2],
}

impl RiviereMonde {
    pub(crate) fn depuis_profil(id: Id, p: &ProfilRiviere) -> Option<Self> {
        if p.axe.len() < 2 || p.axe.len() != p.eau.len() {
            return None;
        }
        let englobant = p.englobant(p.demi_largeur_eau)?;
        Some(Self {
            id,
            axe: p.axe.clone(),
            eau: p.eau.clone(),
            demi_largeur: p.demi_largeur_eau,
            englobant,
        })
    }

    /// Niveau de l'eau au droit de `p` si `p` est dans la largeur du plan d'eau.
    pub(crate) fn niveau_en(&self, p: P2) -> Option<f64> {
        let [a, b] = self.englobant;
        if p[0] < a[0] || p[0] > b[0] || p[1] < a[1] || p[1] > b[1] {
            return None;
        }
        let mut meilleur: Option<(f64, f64)> = None;
        for i in 1..self.axe.len() {
            let (s0, s1) = (self.axe[i - 1], self.axe[i]);
            let d = [s1[0] - s0[0], s1[1] - s0[1]];
            let l2 = d[0] * d[0] + d[1] * d[1];
            let t = if l2 > f64::EPSILON {
                (((p[0] - s0[0]) * d[0] + (p[1] - s0[1]) * d[1]) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let q = [s0[0] + d[0] * t, s0[1] + d[1] * t];
            let ecart = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt();
            if meilleur.is_none_or(|(e, _)| ecart < e) {
                let niveau = self.eau[i - 1] + (self.eau[i] - self.eau[i - 1]) * t;
                meilleur = Some((ecart, niveau));
            }
        }
        meilleur.filter(|(e, _)| *e <= self.demi_largeur).map(|(_, n)| n)
    }
}

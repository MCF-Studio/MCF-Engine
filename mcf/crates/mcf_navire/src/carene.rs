//! Carène : le volume de la coque découpé en petites tranches, qui portent chacune leur poussée d'Archimède et leur
//! résistance de l'eau. Calculée **automatiquement** depuis les sommets du maillage de coque
//! ([`Carene::depuis_sommets`]) : rien à saisir à la main pour un nouveau navire.
//!
//! Repère du navire : celui du modèle glTF, **avant vers +X**, Y en haut, largeur sur Z ; origine où l'on veut (la
//! quille, en général). La coque est supposée symétrique bâbord / tribord, comme celle de tout navire.

use bevy::prelude::*;

/// Une tranche de carène.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tranche {
    /// Centre dans le repère du navire (m).
    pub centre: Vec3,
    /// Volume (m³).
    pub volume: f32,
    /// Épaisseur verticale (m) : sert à l'immersion partielle.
    pub hauteur: f32,
}

/// Une colonne verticale de tranches (même `x`, même `z`) : la hauteur d'eau y est lue une seule fois.
#[derive(Debug, Clone, PartialEq)]
pub struct Colonne {
    /// Tranches, de bas en haut.
    pub tranches: Vec<Tranche>,
}

/// Carène d'un navire.
#[derive(Debug, Clone, PartialEq)]
pub struct Carene {
    /// Colonnes de tranches.
    pub colonnes: Vec<Colonne>,
    /// Coin bas (m, repère du navire).
    pub min: Vec3,
    /// Coin haut.
    pub max: Vec3,
}

impl Carene {
    /// Carène d'une coque d'après les sommets de son maillage (repère du navire), en cases de `pas` m (pas vertical
    /// moitié). Pour chaque tranche de longueur, la demi-largeur à une hauteur donnée est la plus grande |z| des
    /// sommets de la tranche jusqu'à cette hauteur (une coque s'évase en montant) ; le fond est le sommet le plus
    /// bas. Coque creuse ou pont ouvert : le volume est rempli, comme une coque étanche.
    pub fn depuis_sommets(sommets: &[Vec3], pas: f32) -> Option<Self> {
        let pas = pas.clamp(0.1, 4.0);
        if sommets.len() < 4 || sommets.iter().any(|s| !s.is_finite()) {
            return None;
        }
        let (min, max) = sommets
            .iter()
            .fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), s| {
                (a.min(*s), b.max(*s))
            });
        let etendue = max - min;
        if etendue.x < pas || etendue.y < pas * 0.5 || etendue.z < pas * 0.5 {
            return None;
        }
        let dy = pas * 0.5;
        let nx = (etendue.x / pas).ceil() as usize;
        let ny = (etendue.y / dy).ceil() as usize;
        let nz = ((etendue.z / pas).ceil() as usize).max(1);
        if nx * ny * nz > 200_000 {
            return None;
        }
        let mut colonnes: Vec<Colonne> = Vec::new();
        for ix in 0..nx {
            let x0 = min.x + ix as f32 * pas;
            let x = x0 + pas * 0.5;
            // Sommets de la tranche, fenêtre élargie tant qu'elle est vide : un maillage bas poly (ou une boîte) n'a
            // parfois de sommets qu'aux extrémités.
            let mut tranche: Vec<&Vec3> = Vec::new();
            for k in 0..=nx {
                let marge = pas * (0.5 + k as f32);
                tranche = sommets
                    .iter()
                    .filter(|s| s.x >= x - marge && s.x <= x + marge)
                    .collect();
                if !tranche.is_empty() {
                    break;
                }
            }
            if tranche.is_empty() {
                continue;
            }
            let fond = tranche.iter().map(|s| s.y).fold(f32::MAX, f32::min);
            let haut = tranche.iter().map(|s| s.y).fold(f32::MIN, f32::max);
            for iz in 0..nz {
                let z = min.z + (iz as f32 + 0.5) * etendue.z / nz as f32;
                let dz = etendue.z / nz as f32;
                let mut tranches = Vec::new();
                for iy in 0..ny {
                    let y = min.y + (iy as f32 + 0.5) * dy;
                    if y < fond || y > haut {
                        continue;
                    }
                    let demi = tranche
                        .iter()
                        .filter(|s| s.y <= y + dy)
                        .map(|s| s.z.abs())
                        .fold(0.0, f32::max);
                    if z.abs() <= demi {
                        tranches.push(Tranche {
                            centre: Vec3::new(x, y, z),
                            volume: pas * dy * dz,
                            hauteur: dy,
                        });
                    }
                }
                if !tranches.is_empty() {
                    colonnes.push(Colonne { tranches });
                }
            }
        }
        (!colonnes.is_empty()).then_some(Self { colonnes, min, max })
    }

    /// Carène d'une boîte (barge, radeau, ponton) centrée en x et z, fond à y = 0.
    pub fn boite(longueur: f32, largeur: f32, hauteur: f32, pas: f32) -> Self {
        let (l, b, h) = (longueur * 0.5, largeur * 0.5, hauteur);
        let mut sommets = Vec::new();
        for x in [-l, l] {
            for y in [0.0, h] {
                for z in [-b, b] {
                    sommets.push(Vec3::new(x, y, z));
                }
            }
        }
        Self::depuis_sommets(&sommets, pas).unwrap_or(Self {
            colonnes: Vec::new(),
            min: Vec3::ZERO,
            max: Vec3::ZERO,
        })
    }

    /// Toutes les tranches.
    pub fn tranches(&self) -> impl Iterator<Item = &Tranche> {
        self.colonnes.iter().flat_map(|c| c.tranches.iter())
    }

    /// Volume total (m³).
    pub fn volume(&self) -> f32 {
        self.tranches().map(|t| t.volume).sum()
    }

    /// Volume sous le plan horizontal `y` du navire (navire droit), m³.
    pub fn volume_sous(&self, y: f32) -> f32 {
        self.tranches()
            .map(|t| t.volume * immersion(y - t.centre.y, t.hauteur))
            .sum()
    }

    /// Centre du volume entier (m, repère du navire).
    pub fn centroide(&self) -> Vec3 {
        let v = self.volume().max(1e-6);
        self.tranches().map(|t| t.centre * t.volume).sum::<Vec3>() / v
    }

    /// Hauteur (repère du navire) du plan de flottaison pour une masse donnée, navire droit en eau calme
    /// (dichotomie).
    pub fn flottaison_au_repos(&self, masse_kg: f32, rho_eau: f32) -> f32 {
        let volume_vise = masse_kg / rho_eau;
        let (mut a, mut b) = (self.min.y, self.max.y);
        for _ in 0..40 {
            let m = (a + b) * 0.5;
            if self.volume_sous(m) < volume_vise {
                a = m;
            } else {
                b = m;
            }
        }
        (a + b) * 0.5
    }
}

/// Part immergée (0 à 1) d'une tranche d'épaisseur `hauteur` dont le centre est à `profondeur` m sous l'eau
/// (négatif : au-dessus).
#[inline]
pub fn immersion(profondeur: f32, hauteur: f32) -> f32 {
    (profondeur / hauteur.max(1e-4) + 0.5).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boite_volume_et_flottaison() {
        let c = Carene::boite(10.0, 4.0, 2.0, 0.5);
        assert!((c.volume() - 80.0).abs() < 2.0, "{}", c.volume());
        // 20 t dans l'eau de mer (1 025 kg/m³) : 19,5 m³ sous l'eau, soit ~0,49 m d'enfoncement pour 40 m².
        let y = c.flottaison_au_repos(20_000.0, 1025.0);
        assert!((y - 20_000.0 / 1025.0 / 40.0).abs() < 0.05, "{y}");
    }

    #[test]
    fn coque_effilee_plus_petite_que_sa_boite() {
        // Coque en V : la demi-largeur croît avec la hauteur, pointes à l'avant et à l'arrière.
        let mut s = Vec::new();
        for i in 0..=20 {
            let x = -7.0 + i as f32 * 0.7;
            let effile = 1.0 - (x / 7.0) * (x / 7.0);
            for j in 0..=6 {
                let y = j as f32 * 0.5;
                let demi = 2.2 * effile * (y / 3.0).sqrt();
                s.push(Vec3::new(x, y, demi));
                s.push(Vec3::new(x, y, -demi));
            }
        }
        let c = Carene::depuis_sommets(&s, 0.5).expect("carène");
        let boite = 14.0 * 4.4 * 3.0;
        assert!(
            c.volume() > 0.2 * boite && c.volume() < 0.8 * boite,
            "{}",
            c.volume()
        );
        // Symétrique : centroïde sur l'axe.
        assert!(c.centroide().z.abs() < 0.05);
    }
}

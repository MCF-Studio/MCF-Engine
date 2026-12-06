//! Relief : grille d'altitudes (source sculptée), pinceaux, profils en long des routes et terrain final terrassé.
//! Le terrain final est **dérivé** (source + routes) : retracer une route ne détruit jamais le relief sculpté.

use std::collections::BTreeMap;

use mcf_geo::{P2, TableProfils, distance};

use crate::geometrie::GeoReseau;
use crate::ids::{Id, melanger};
use crate::manifeste::Manifeste;

/// Grille régulière d'altitudes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Relief {
    /// Échantillons en X.
    pub nx: usize,
    /// Échantillons en Z.
    pub nz: usize,
    /// Distance entre échantillons (m).
    pub resolution: f64,
    /// Coin `(x, z)` minimal.
    pub origine: P2,
    /// Altitudes, ligne par ligne (Z puis X).
    pub h: Vec<f32>,
}

/// Rectangle d'échantillons `[x0, x1) × [z0, z1)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zone {
    /// X début.
    pub x0: usize,
    /// Z début.
    pub z0: usize,
    /// X fin (exclu).
    pub x1: usize,
    /// Z fin (exclu).
    pub z1: usize,
}

impl Zone {
    /// Vide ?
    pub fn vide(&self) -> bool {
        self.x0 >= self.x1 || self.z0 >= self.z1
    }

    /// Union.
    pub fn union(self, o: Zone) -> Zone {
        if self.vide() {
            return o;
        }
        if o.vide() {
            return self;
        }
        Zone {
            x0: self.x0.min(o.x0),
            z0: self.z0.min(o.z0),
            x1: self.x1.max(o.x1),
            z1: self.z1.max(o.z1),
        }
    }
}

/// Outils de sculpture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pinceau {
    /// Monter.
    Lever,
    /// Creuser.
    Abaisser,
    /// Adoucir.
    Lisser,
    /// Ramener à une altitude cible.
    Aplanir,
    /// Relief naturel (bruit fractal).
    Naturel,
}

impl Pinceau {
    /// Tous les pinceaux.
    pub const TOUS: [Self; 5] = [
        Self::Lever,
        Self::Abaisser,
        Self::Lisser,
        Self::Aplanir,
        Self::Naturel,
    ];

    /// Nom affiché.
    pub const fn nom(self) -> &'static str {
        match self {
            Self::Lever => "Lever",
            Self::Abaisser => "Abaisser",
            Self::Lisser => "Lisser",
            Self::Aplanir => "Aplanir",
            Self::Naturel => "Relief naturel",
        }
    }
}

fn lisse(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Bruit de valeur 2D dans `[0, 1]`, déterministe.
fn bruit(graine: u64, x: f64, z: f64) -> f64 {
    let (ix, iz) = (x.floor(), z.floor());
    let (fx, fz) = (lisse(x - ix), lisse(z - iz));
    let v = |a: f64, b: f64| {
        let mut s = graine
            ^ ((a as i64 as u64).wrapping_mul(0x9E37_79B9))
            ^ ((b as i64 as u64).wrapping_mul(0x85EB_CA6B) << 1);
        (melanger(&mut s) >> 11) as f64 / (1u64 << 53) as f64
    };
    let a = v(ix, iz) + (v(ix + 1.0, iz) - v(ix, iz)) * fx;
    let b = v(ix, iz + 1.0) + (v(ix + 1.0, iz + 1.0) - v(ix, iz + 1.0)) * fx;
    a + (b - a) * fz
}

/// Bruit fractal dans `[-1, 1]` (longueur d'onde de base `onde` m).
pub fn fractal(graine: u64, p: P2, onde: f64) -> f64 {
    let (mut somme, mut amp, mut freq, mut total) = (0.0, 1.0, 1.0 / onde, 0.0);
    for octave in 0..5u64 {
        somme += amp * bruit(graine.wrapping_add(octave), p[0] * freq, p[1] * freq);
        total += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    (somme / total) * 2.0 - 1.0
}

impl Relief {
    /// Relief plat à l'altitude donnée, aux dimensions du manifeste.
    pub fn plat(m: &Manifeste, altitude: f64) -> Self {
        let (nx, nz) = m.echantillons();
        Self {
            nx,
            nz,
            resolution: m.resolution_relief_m,
            origine: m.bornes().0,
            h: vec![altitude as f32; nx * nz],
        }
    }

    /// Indice d'un échantillon.
    pub fn index(&self, ix: usize, iz: usize) -> usize {
        iz * self.nx + ix
    }

    /// Position d'un échantillon.
    pub fn position(&self, ix: usize, iz: usize) -> P2 {
        [
            self.origine[0] + ix as f64 * self.resolution,
            self.origine[1] + iz as f64 * self.resolution,
        ]
    }

    /// Altitude interpolée (bornée aux bords).
    pub fn hauteur(&self, p: P2) -> f64 {
        if self.nx == 0 || self.nz == 0 {
            return 0.0;
        }
        let fx = ((p[0] - self.origine[0]) / self.resolution).clamp(0.0, (self.nx - 1) as f64);
        let fz = ((p[1] - self.origine[1]) / self.resolution).clamp(0.0, (self.nz - 1) as f64);
        let (x0, z0) = (fx.floor() as usize, fz.floor() as usize);
        let (x1, z1) = ((x0 + 1).min(self.nx - 1), (z0 + 1).min(self.nz - 1));
        let (tx, tz) = (fx - x0 as f64, fz - z0 as f64);
        let g = |x: usize, z: usize| f64::from(self.h[self.index(x, z)]);
        let a = g(x0, z0) + (g(x1, z0) - g(x0, z0)) * tx;
        let b = g(x0, z1) + (g(x1, z1) - g(x0, z1)) * tx;
        a + (b - a) * tz
    }

    /// Altitude **du maillage affiché** au point `p` : mêmes triangles que l'éditeur (diagonale de `(x1, z0)` à
    /// `(x0, z1)` dans chaque case), pas l'interpolation bilinéaire de [`Relief::hauteur`]. Sur une maille de 4 m les
    /// deux diffèrent de plusieurs centimètres : ce qui doit **toucher** le sol affiché (pieds) prend celle-ci.
    pub fn hauteur_maillage(&self, p: P2) -> f64 {
        if self.nx == 0 || self.nz == 0 {
            return 0.0;
        }
        let fx = ((p[0] - self.origine[0]) / self.resolution).clamp(0.0, (self.nx - 1) as f64);
        let fz = ((p[1] - self.origine[1]) / self.resolution).clamp(0.0, (self.nz - 1) as f64);
        let (x0, z0) = (fx.floor() as usize, fz.floor() as usize);
        let (x1, z1) = ((x0 + 1).min(self.nx - 1), (z0 + 1).min(self.nz - 1));
        let (tx, tz) = (fx - x0 as f64, fz - z0 as f64);
        let g = |x: usize, z: usize| f64::from(self.h[self.index(x, z)]);
        if tx + tz <= 1.0 {
            // Triangle (x0, z0), (x1, z0), (x0, z1).
            g(x0, z0) + (g(x1, z0) - g(x0, z0)) * tx + (g(x0, z1) - g(x0, z0)) * tz
        } else {
            // Triangle (x1, z1), (x0, z1), (x1, z0).
            g(x1, z1) + (g(x0, z1) - g(x1, z1)) * (1.0 - tx) + (g(x1, z0) - g(x1, z1)) * (1.0 - tz)
        }
    }

    /// Normale du terrain (Y vers le haut).
    pub fn normale(&self, p: P2) -> [f64; 3] {
        let e = self.resolution;
        let dx = self.hauteur([p[0] + e, p[1]]) - self.hauteur([p[0] - e, p[1]]);
        let dz = self.hauteur([p[0], p[1] + e]) - self.hauteur([p[0], p[1] - e]);
        let n = [-dx, 2.0 * e, -dz];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        [n[0] / l, n[1] / l, n[2] / l]
    }

    /// Zone d'échantillons couvrant un disque.
    pub fn zone_disque(&self, c: P2, r: f64) -> Zone {
        let f = |v: f64, o: f64, n: usize| (((v - o) / self.resolution).floor().max(0.0) as usize).min(n);
        let g =
            |v: f64, o: f64, n: usize| ((((v - o) / self.resolution).ceil() + 1.0).max(0.0) as usize).min(n);
        Zone {
            x0: f(c[0] - r, self.origine[0], self.nx),
            z0: f(c[1] - r, self.origine[1], self.nz),
            x1: g(c[0] + r, self.origine[0], self.nx),
            z1: g(c[1] + r, self.origine[1], self.nz),
        }
    }

    /// Copie des altitudes d'une zone.
    pub fn copier(&self, z: Zone) -> Vec<f32> {
        let mut v = Vec::with_capacity((z.x1 - z.x0) * (z.z1 - z.z0));
        for iz in z.z0..z.z1 {
            let i = self.index(z.x0, iz);
            v.extend_from_slice(&self.h[i..i + (z.x1 - z.x0)]);
        }
        v
    }

    /// Remet des altitudes copiées par `copier`.
    pub fn coller(&mut self, z: Zone, valeurs: &[f32]) {
        let w = z.x1 - z.x0;
        for (k, iz) in (z.z0..z.z1).enumerate() {
            let i = self.index(z.x0, iz);
            self.h[i..i + w].copy_from_slice(&valeurs[k * w..(k + 1) * w]);
        }
    }

    /// Applique un coup de pinceau. `force` : mètres par coup (lever, abaisser, naturel) ou fraction 0–1 (lisser,
    /// aplanir). Renvoie la zone modifiée.
    #[allow(clippy::too_many_arguments)]
    pub fn pinceau(
        &mut self,
        outil: Pinceau,
        centre: P2,
        rayon: f64,
        force: f64,
        cible: f64,
        graine: u64,
        bornes: (f64, f64),
    ) -> Zone {
        if !(rayon.is_finite() && force.is_finite() && cible.is_finite()) || rayon <= 0.0 {
            return Zone {
                x0: 0,
                z0: 0,
                x1: 0,
                z1: 0,
            };
        }
        let zone = self.zone_disque(centre, rayon);
        let avant = if outil == Pinceau::Lisser {
            Some(self.clone_zone_voisine(zone))
        } else {
            None
        };
        for iz in zone.z0..zone.z1 {
            for ix in zone.x0..zone.x1 {
                let p = self.position(ix, iz);
                let d = distance(p, centre);
                if d >= rayon {
                    continue;
                }
                let w = lisse(1.0 - d / rayon);
                let i = self.index(ix, iz);
                let h = f64::from(self.h[i]);
                let nouveau = match outil {
                    Pinceau::Lever => h + force * w,
                    Pinceau::Abaisser => h - force * w,
                    Pinceau::Aplanir => h + (cible - h) * (force.clamp(0.0, 1.0) * w),
                    Pinceau::Naturel => h + force * w * fractal(graine, p, rayon.max(8.0)),
                    Pinceau::Lisser => {
                        let moy = avant
                            .as_ref()
                            .map(|(g, z0)| moyenne_3x3(g, z0, ix, iz))
                            .unwrap_or(h);
                        h + (moy - h) * (force.clamp(0.0, 1.0) * w)
                    }
                };
                self.h[i] = nouveau.clamp(bornes.0, bornes.1) as f32;
            }
        }
        zone
    }

    fn clone_zone_voisine(&self, z: Zone) -> (Relief, Zone) {
        let zz = Zone {
            x0: z.x0.saturating_sub(1),
            z0: z.z0.saturating_sub(1),
            x1: (z.x1 + 1).min(self.nx),
            z1: (z.z1 + 1).min(self.nz),
        };
        let r = Relief {
            nx: zz.x1 - zz.x0,
            nz: zz.z1 - zz.z0,
            resolution: self.resolution,
            origine: self.position(zz.x0, zz.z0),
            h: self.copier(zz),
        };
        (r, zz)
    }
}

fn moyenne_3x3(g: &Relief, z0: &Zone, ix: usize, iz: usize) -> f64 {
    let (lx, lz) = (ix as i64 - z0.x0 as i64, iz as i64 - z0.z0 as i64);
    let (mut s, mut n) = (0.0, 0.0);
    for dz in -1..=1 {
        for dx in -1..=1 {
            let (x, z) = (lx + dx, lz + dz);
            if x >= 0 && z >= 0 && (x as usize) < g.nx && (z as usize) < g.nz {
                s += f64::from(g.h[g.index(x as usize, z as usize)]);
                n += 1.0;
            }
        }
    }
    if n > 0.0 { s / n } else { 0.0 }
}

/// Profil en long d'un tronçon : altitudes à intervalles réguliers le long de l'axe complet.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfilLong {
    /// Pas d'échantillonnage (m).
    pub pas: f64,
    /// Altitudes, de `0` à la longueur de l'axe.
    pub h: Vec<f64>,
    /// Portions plus raides que la pente maximale de la classe : intervalles `[début, fin]` d'abscisses (m), à
    /// signaler (la pente n'est pas imposée, voir `profil_troncon`).
    pub trop_raide: Vec<[f64; 2]>,
    /// Portions au-dessus de l'eau, en pont provisoire (voir [`DEGAGEMENT_PONT_M`]) : intervalles `[début, fin]`
    /// d'abscisses (m), d'une rive à l'autre. Le terrain n'y est pas terrassé.
    pub ponts: Vec<[f64; 2]>,
    /// Dévers au départ des carrefours inclinés (0 à 2), voir [`ProfilLong::devers`].
    pub devers: Vec<Devers>,
}

/// Dévers d'une route au départ d'un carrefour incliné : à la coupe, la chaussée a la pente en travers du plan du
/// carrefour (sinon le bord du carrefour, incliné, et la chaussée, plate en travers, feraient une marche) ; elle la
/// perd linéairement sur [`RACCORD_CARREFOUR_M`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Devers {
    /// Milieu de la coupe (m).
    pub origine: P2,
    /// Direction de l'axe en s'éloignant du carrefour (unitaire).
    pub axe: P2,
    /// Pente en travers vers la gauche de `axe` (m par m).
    pub pente: f64,
    /// Demi-largeur de la plate-forme (m) : au-delà, le dévers garde la valeur du bord (référence des talus).
    pub demi: f64,
}

impl ProfilLong {
    /// Écart d'altitude dû au dévers en `p` (m), à ajouter à [`ProfilLong::altitude`] de l'abscisse de `p` : nul
    /// sur l'axe et au-delà du raccord.
    pub fn devers(&self, p: P2) -> f64 {
        self.devers
            .iter()
            .map(|v| {
                let r = [p[0] - v.origine[0], p[1] - v.origine[1]];
                let d = r[0] * v.axe[0] + r[1] * v.axe[1];
                let l = (-r[0] * v.axe[1] + r[1] * v.axe[0]).clamp(-v.demi, v.demi);
                v.pente * l * (1.0 - d.max(0.0) / RACCORD_CARREFOUR_M).max(0.0)
            })
            .sum()
    }

    /// Bandes dérivées suivant le profil vertical à 2 cm près aux stations de référence. Les sommets horizontaux
    /// et les coupes des carrefours sont obligatoires ; seules les stations supplémentaires sont adaptatives.
    /// La subdivision binaire borne le travail à O(n log n), même pour un profil très accidenté.
    pub fn bandes_adaptees(
        &self,
        g: &crate::geometrie::GeoTroncon,
        profil: &mcf_geo::ProfilRoute,
    ) -> (Vec<mcf_geo::Bande>, Vec<f64>) {
        const TOLERANCE_M: f64 = 0.02;
        let obligatoires = g.abscisses_rognees();
        if self.pas <= 0.0 || self.h.len() < 2 {
            let h = obligatoires.iter().map(|s| self.altitude(*s)).collect();
            return (g.bandes.clone(), h);
        }
        let mut stations = Vec::new();
        for w in obligatoires.windows(2) {
            let a = (w[0] / self.pas).floor() as usize + 1;
            let b = (w[1] / self.pas).ceil() as usize;
            let (debut, fin) = (self.altitude(w[0]), self.altitude(w[1]));
            // Cas courant (plat ou pente régulière) : aucune allocation temporaire ni subdivision.
            if (a..b.min(self.h.len())).all(|i| {
                let s = i as f64 * self.pas;
                let t = (s - w[0]) / (w[1] - w[0]);
                (self.h[i] - (debut + (fin - debut) * t)).abs() <= TOLERANCE_M
            }) {
                stations.extend_from_slice(w);
                continue;
            }
            let mut candidates = vec![w[0]];
            for i in a..b.min(self.h.len()) {
                let s = i as f64 * self.pas;
                if s > w[0] + 1e-9 && s < w[1] - 1e-9 {
                    candidates.push(s);
                }
            }
            candidates.push(w[1]);
            let h: Vec<_> = candidates.iter().map(|s| self.altitude(*s)).collect();
            let mut garder = vec![false; candidates.len()];
            garder[0] = true;
            garder[candidates.len() - 1] = true;
            let mut pile = vec![(0, candidates.len() - 1)];
            while let Some((a, b)) = pile.pop() {
                if b - a < 2 {
                    continue;
                }
                let trop_ecarte = (a + 1..b).any(|i| {
                    let t = (candidates[i] - candidates[a]) / (candidates[b] - candidates[a]);
                    (h[i] - (h[a] + (h[b] - h[a]) * t)).abs() > TOLERANCE_M
                });
                if trop_ecarte {
                    let milieu = (a + b) / 2;
                    garder[milieu] = true;
                    pile.push((a, milieu));
                    pile.push((milieu, b));
                }
            }
            stations.extend(
                candidates
                    .into_iter()
                    .zip(garder)
                    .filter_map(|(s, garde)| garde.then_some(s)),
            );
        }
        stations.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        // Interpolation dans chaque segment rogné : on conserve les sommets et les onglets d'origine, et on
        // évite de reparcourir tout l'axe à chaque station (coût linéaire de la reconstruction horizontale).
        let mut axe = Vec::with_capacity(stations.len());
        let mut segment = 0;
        for &s in &stations {
            while segment + 2 < obligatoires.len() && s > obligatoires[segment + 1] + 1e-9 {
                segment += 1;
            }
            let a = g.axe_rogne[segment];
            let b = g.axe_rogne[segment + 1];
            let t = ((s - obligatoires[segment]) / (obligatoires[segment + 1] - obligatoires[segment]))
                .clamp(0., 1.);
            axe.push(if (s - obligatoires[segment]).abs() < 1e-9 {
                a
            } else if (s - obligatoires[segment + 1]).abs() < 1e-9 {
                b
            } else {
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            });
        }
        let h = stations.iter().map(|s| self.altitude(*s)).collect();
        (mcf_geo::bandes(&axe, profil), h)
    }

    /// Altitude à l'abscisse `d`.
    pub fn altitude(&self, d: f64) -> f64 {
        if self.h.is_empty() {
            return 0.0;
        }
        let f = (d / self.pas).clamp(0.0, (self.h.len() - 1) as f64);
        let i = f.floor() as usize;
        let j = (i + 1).min(self.h.len() - 1);
        self.h[i] + (self.h[j] - self.h[i]) * (f - i as f64)
    }
}

/// Plan d'un carrefour : il épouse la pente du terrain (bornée à [`PENTE_MAX_CARREFOUR`]) au lieu d'être un plateau
/// horizontal. Sur une pente douce, poser une route et ses carrefours ne déplace donc (presque) pas de terrain ; un
/// plateau plat imposait un déblai d'un côté, un remblai de l'autre et un raccord raide à chaque bras.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PlanCarrefour {
    /// Centre (position du nœud, m).
    pub centre: P2,
    /// Altitude au centre (m).
    pub h: f64,
    /// Pente `(dh/dx, dh/dz)`.
    pub pente: [f64; 2],
}

impl PlanCarrefour {
    /// Altitude du plan en `p` (prolongé au-delà de l'emprise pour les talus et les bras).
    pub fn altitude(&self, p: P2) -> f64 {
        self.h + self.pente[0] * (p[0] - self.centre[0]) + self.pente[1] * (p[1] - self.centre[1])
    }
}

/// Pente maximale du plan d'un carrefour (8 %) : au-delà, le carrefour reste incliné de 8 % et ses bras se raccordent
/// au terrain (voir `profil_troncon`).
pub const PENTE_MAX_CARREFOUR: f64 = 0.08;

/// Plan d'un nœud : moyenne et pente (moindres carrés) du relief sur une grille de 5 × 5 points couvrant
/// l'emprise du carrefour (6 m de rayon au moins), pente bornée à [`PENTE_MAX_CARREFOUR`].
fn plan_noeud(n: &crate::geometrie::GeoNoeud, relief: &Relief, eau: Option<f64>) -> PlanCarrefour {
    let c = n.position;
    let r = n
        .carrefour
        .emprise
        .iter()
        .map(|p| distance(*p, c))
        .fold(6.0, f64::max);
    let (mut somme, mut sx, mut sz, mut xx) = (0.0, 0.0, 0.0, 0.0);
    for i in -2..=2 {
        for j in -2..=2 {
            let (dx, dz) = (f64::from(i) * r * 0.5, f64::from(j) * r * 0.5);
            let h = relief.hauteur([c[0] + dx, c[1] + dz]);
            somme += h;
            sx += dx * h;
            sz += dz * h;
            xx += dx * dx;
        }
    }
    // Grille symétrique : Σdx² = Σdz², Σdx·dz = 0.
    let mut pente = [sx / xx, sz / xx];
    let norme = (pente[0] * pente[0] + pente[1] * pente[1]).sqrt();
    if norme > PENTE_MAX_CARREFOUR {
        let k = PENTE_MAX_CARREFOUR / norme;
        pente = [pente[0] * k, pente[1] * k];
    }
    let h = somme / 25.0;
    // Carrefour dans l'eau (bout d'un pont) : plat, à la hauteur du tablier.
    if let Some(e) = eau
        && h < e + SEUIL_EAU_M
    {
        return PlanCarrefour {
            centre: c,
            h: e + DEGAGEMENT_PONT_M,
            pente: [0.0, 0.0],
        };
    }
    PlanCarrefour { centre: c, h, pente }
}

/// Altitudes du réseau : nœuds et profils en long.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AltitudesReseau {
    /// Altitude de chaque nœud (au centre de son plan, voir [`AltitudesReseau::plans`]).
    pub noeuds: BTreeMap<Id, f64>,
    /// Plan (incliné) de chaque nœud.
    pub plans: BTreeMap<Id, PlanCarrefour>,
    /// Profil de chaque tronçon.
    pub troncons: BTreeMap<Id, ProfilLong>,
    /// Plans imposés aux deux bouts de chaque profil quand il a été calculé (reprise incrémentale).
    pub extremites: BTreeMap<Id, (Option<PlanCarrefour>, Option<PlanCarrefour>)>,
}

/// Pas d'échantillonnage des profils en long (m).
pub const PAS_PROFIL_M: f64 = 2.0;

/// État précédent, pour ne recalculer que les profils dont une donnée a changé.
pub struct Reprise<'a> {
    /// Géométrie précédente.
    pub geo: &'a GeoReseau,
    /// Altitudes précédentes.
    pub altitudes: &'a AltitudesReseau,
    /// Rectangle `(min, max)` (m) du relief source modifié depuis (`None` : relief inchangé).
    pub relief_touche: Option<[P2; 2]>,
}

/// Calcule les altitudes du réseau sur le relief source : le terrain lissé, ramené aux nœuds aux deux bouts, puis
/// borné par la pente maximale de la classe.
///
/// `eau` : niveau de la mer (m), `None` sans mer. Au-dessus de l'eau, la route passe en pont provisoire.
pub fn altitudes_reseau(
    reseau: &crate::reseau::Reseau,
    geo: &GeoReseau,
    relief: &Relief,
    profils: &TableProfils,
    eau: Option<f64>,
) -> AltitudesReseau {
    altitudes_reseau_depuis(reseau, geo, relief, profils, eau, None)
}

/// Comme [`altitudes_reseau`], en reprenant tel quel le profil d'un tronçon dont la géométrie, les altitudes des deux
/// bouts et le relief sous l'axe n'ont pas changé : même résultat, calcul local.
pub fn altitudes_reseau_depuis(
    reseau: &crate::reseau::Reseau,
    geo: &GeoReseau,
    relief: &Relief,
    profils: &TableProfils,
    eau: Option<f64>,
    reprise: Option<&Reprise<'_>>,
) -> AltitudesReseau {
    // La reprise suppose le même niveau d'eau : un changement du manifeste refait tout (`Carte::derive`).
    let mut alt = AltitudesReseau::default();
    for (id, n) in &geo.noeuds {
        let plan = plan_noeud(n, relief, eau);
        alt.noeuds.insert(*id, plan.h);
        alt.plans.insert(*id, plan);
    }
    // Marge : `hauteur` lit les échantillons voisins du point.
    let marge = relief.resolution * 1.5;
    for (id, g) in &geo.troncons {
        let Some(t) = reseau.troncons.get(id) else {
            continue;
        };
        let (ha, hb) = (alt.plans.get(&t.de).copied(), alt.plans.get(&t.vers).copied());
        let repris = reprise.and_then(|r| {
            let ancien = r.altitudes.troncons.get(id)?;
            let meme = r.geo.troncons.get(id) == Some(g)
                && r.altitudes.extremites.get(id) == Some(&(ha, hb))
                && r.relief_touche.is_none_or(|[a, b]| {
                    let [mn, mx] = englobant(&g.axe);
                    mx[0] + marge < a[0]
                        || mn[0] - marge > b[0]
                        || mx[1] + marge < a[1]
                        || mn[1] - marge > b[1]
                });
            meme.then(|| ancien.clone())
        });
        let profil = repris.unwrap_or_else(|| profil_troncon(g, ha, hb, relief, profils, eau));
        alt.troncons.insert(*id, profil);
        alt.extremites.insert(*id, (ha, hb));
    }
    alt
}

/// Rectangle englobant `(min, max)` de points.
pub fn englobant(points: &[P2]) -> [P2; 2] {
    let (mut mn, mut mx) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in points {
        for k in 0..2 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    }
    [mn, mx]
}

/// Profil en long d'un tronçon (spec §4.4) : la route **suit le relief sculpté** sous son axe, à peine lissée (le
/// bruit d'une maille de relief), et reste plate à l'altitude du carrefour sur toute la longueur de son recul (`ha`
/// / `hb` quand ils sont connus) : la chaussée arrive au carrefour plat sans marche. La pente maximale de la classe
/// n'est **pas** imposée : une portion trop raide est signalée ([`ProfilLong::trop_raide`]) et se corrige en
/// sculptant le relief. (L'ancienne règle bornait la pente : sur un relief raide la route s'écartait du terrain de
/// plusieurs dizaines de mètres et le terrassement le défigurait.)
fn profil_troncon(
    g: &crate::geometrie::GeoTroncon,
    ha: Option<PlanCarrefour>,
    hb: Option<PlanCarrefour>,
    relief: &Relief,
    profils: &TableProfils,
    eau: Option<f64>,
) -> ProfilLong {
    let n = ((g.longueur / PAS_PROFIL_M).ceil() as usize).max(1);
    let pas = g.longueur / n as f64;
    let mut h: Vec<f64> = (0..=n)
        .map(|i| relief.hauteur(mcf_geo::point_a(&g.axe, i as f64 * pas).unwrap_or(g.axe[0])))
        .collect();
    let pente_max = profils.get(g.classe).pente_max;
    let ponts = eau.map_or_else(Vec::new, |e| poser_ponts(&mut h, pas, e, pente_max));
    // Échantillons tenus : plat du carrefour de départ jusqu'à un pas après son recul (l'altitude au bout de la
    // chaussée interpole deux échantillons tenus : exactement celle du carrefour), de même à l'arrivée.
    let (fin_plat_a, debut_plat_b) = (g.recul_debut + pas, g.longueur - g.recul_fin - pas);
    let point = |d: f64| mcf_geo::point_a(&g.axe, d.clamp(0.0, g.longueur)).unwrap_or(g.axe[0]);
    // Tronçon court entre deux carrefours : pas la place de raccorder au terrain, pente régulière entre les plans.
    let court = debut_plat_b - fin_plat_a < 2.0 * pas;
    let tenu: Vec<Option<f64>> = (0..=n)
        .map(|i| {
            let d = i as f64 * pas;
            match (ha, hb) {
                (Some(a), _) if i == 0 || d < fin_plat_a => Some(a.altitude(point(d))),
                (_, Some(b)) if i == n || d > debut_plat_b => Some(b.altitude(point(d))),
                (Some(a), Some(b)) if court => {
                    let (va, vb) = (a.altitude(point(fin_plat_a)), b.altitude(point(debut_plat_b)));
                    let t = ((d - fin_plat_a) / (debut_plat_b - fin_plat_a).max(1e-9)).clamp(0.0, 1.0);
                    Some(va + (vb - va) * t)
                }
                _ => None,
            }
        })
        .collect();
    let tenir = |h: &mut [f64]| {
        for (hi, t) in h.iter_mut().zip(&tenu) {
            if let Some(v) = t {
                *hi = *v;
            }
        }
    };
    tenir(&mut h);
    // Moyenne glissante sur ±LISSAGE_PROFIL_M, trois passes (≈ gaussienne) : efface le bruit de la maille du relief
    // et raccorde en douceur les plats des carrefours au terrain.
    let k = ((LISSAGE_PROFIL_M / pas).round() as usize).max(1);
    for _ in 0..3 {
        let mut cumul = Vec::with_capacity(n + 2);
        cumul.push(0.0);
        for v in &h {
            cumul.push(cumul.last().copied().unwrap_or(0.0) + v);
        }
        for (i, hi) in h.iter_mut().enumerate().skip(1).take(n.saturating_sub(1)) {
            let a = i.saturating_sub(k);
            let b = (i + k).min(n);
            *hi = (cumul[b + 1] - cumul[a]) / (b - a + 1) as f64;
        }
        tenir(&mut h);
    }
    // Raccord en sortie de carrefour : la route part dans le prolongement du plan du carrefour et rejoint le profil
    // du terrain sur [`RACCORD_CARREFOUR_M`] (déblai ou remblai entre les deux, talutés). Sur une pente plus douce
    // que [`PENTE_MAX_CARREFOUR`], plan et terrain se confondent : rien ne bouge. Sans raccord, un carrefour en haut
    // d'une pente finissait en marche : le plat tenu puis l'altitude du terrain (−4,5 m sur 6 m mesurés).
    if !court {
        let fondu = |x: f64| {
            let t = (x / RACCORD_CARREFOUR_M).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        for (i, hi) in h.iter_mut().enumerate() {
            let d = i as f64 * pas;
            // Seulement au bout d'un vrai carrefour (un plateau, donc un recul) ; une impasse suit le terrain.
            if let Some(a) = ha
                && g.recul_debut > 0.0
                && d > fin_plat_a
            {
                let base = a.altitude(point(d));
                *hi = base + (*hi - base) * fondu(d - fin_plat_a);
            }
            if let Some(b) = hb
                && g.recul_fin > 0.0
                && d < debut_plat_b
            {
                let base = b.altitude(point(d));
                *hi = base + (*hi - base) * fondu(debut_plat_b - d);
            }
        }
    }
    // Portions plus raides que la classe ne le permet, pente mesurée sur [`BASE_PENTE_M`] (pas sur un seul pas : le
    // bruit de la maille du relief), en intervalles d'abscisses fusionnés.
    let k = ((BASE_PENTE_M / pas).round() as usize).clamp(1, n);
    let mut trop_raide: Vec<[f64; 2]> = Vec::new();
    for i in 0..=n - k {
        if (h[i + k] - h[i]).abs() > pente_max * k as f64 * pas + 1e-9 {
            let (a, b) = (i as f64 * pas, (i + k) as f64 * pas);
            match trop_raide.last_mut() {
                Some(r) if r[1] >= a - 1e-9 => r[1] = r[1].max(b),
                _ => trop_raide.push([a, b]),
            }
        }
    }
    // Dévers aux bouts tenus par un carrefour incliné.
    let mut devers = Vec::new();
    for (plan, s, vers) in [
        (ha.filter(|_| g.recul_debut > 0.0), g.recul_debut, 1.0),
        (hb.filter(|_| g.recul_fin > 0.0), g.longueur - g.recul_fin, -1.0),
    ] {
        let Some(plan) = plan else { continue };
        let o = point(s);
        let q = point(s + vers * 0.5);
        let l = distance(o, q);
        if l < 1e-6 {
            continue;
        }
        let axe = [(q[0] - o[0]) / l, (q[1] - o[1]) / l];
        let pente = -plan.pente[0] * axe[1] + plan.pente[1] * axe[0];
        if pente.abs() > 1e-6 {
            devers.push(Devers {
                origine: o,
                axe,
                pente,
                demi: profils.get(g.classe).emprise_m() * 0.5 + banquette(relief.resolution),
            });
        }
    }
    ProfilLong {
        pas,
        h,
        trop_raide,
        ponts,
        devers,
    }
}

/// Hauteur du tablier d'un pont provisoire au-dessus de la mer (m). Provisoire : l'outil pont (E-8) posera le vrai
/// tablier, ses piles et son gabarit de navigation.
pub const DEGAGEMENT_PONT_M: f64 = 4.0;
/// Un échantillon du relief à moins de ce seuil au-dessus de la mer compte comme de l'eau (m).
pub const SEUIL_EAU_M: f64 = 0.5;

/// Remplace, dans le profil brut `h` (relief sous l'axe, pas `pas`), chaque passage sur l'eau par un pont
/// provisoire : rampe depuis chaque rive à 90 % de `pente_max`, plat à `eau + DEGAGEMENT_PONT_M`, jamais sous la
/// droite entre les deux rives. Un bout sans rive (carrefour dans l'eau) part de la hauteur du tablier. Rend les
/// intervalles d'abscisses `[rive, rive]`.
fn poser_ponts(h: &mut [f64], pas: f64, eau: f64, pente_max: f64) -> Vec<[f64; 2]> {
    let n = h.len();
    let haut = eau + DEGAGEMENT_PONT_M;
    let pente = (pente_max * 0.9).max(0.01);
    let mut ponts = Vec::new();
    let mut i = 0;
    while i < n {
        if h[i] >= eau + SEUIL_EAU_M {
            i += 1;
            continue;
        }
        let debut = i;
        while i < n && h[i] < eau + SEUIL_EAU_M {
            i += 1;
        }
        // Rives : derniers échantillons secs avant et après (ou le bout du tronçon).
        let ia = debut.saturating_sub(1);
        let ib = i.min(n - 1);
        let ha = if debut > 0 { h[ia] } else { haut };
        let hb = if i < n { h[ib] } else { haut };
        let (da, db) = (ia as f64 * pas, ib as f64 * pas);
        for (j, hj) in h.iter_mut().enumerate().take(i).skip(debut) {
            let d = j as f64 * pas;
            let t = if db > da { (d - da) / (db - da) } else { 0.0 };
            let droite = ha + (hb - ha) * t;
            let rampes = haut.min(ha + pente * (d - da)).min(hb + pente * (db - d));
            *hj = droite.max(rampes);
        }
        ponts.push([da, db]);
    }
    ponts
}

/// Longueur du raccord entre le plateau d'un carrefour et le profil du terrain (m), voir `profil_troncon`.
pub const RACCORD_CARREFOUR_M: f64 = 24.0;
/// Longueur sur laquelle la pente d'une route est mesurée pour la signaler (m).
pub const BASE_PENTE_M: f64 = 10.0;
/// Demi-fenêtre de lissage du profil en long (m) : deux mailles d'un relief à 4 m.
pub const LISSAGE_PROFIL_M: f64 = 8.0;
/// Pente des talus (largeur horizontale / hauteur) : 1 pour 3, un talus herbeux qui se raccorde au paysage.
pub const TALUS: f64 = 3.0;
/// Largeur maximale d'un talus (m). Au-delà de `TALUS_MAX_M / TALUS` de dénivelé, le talus se raidit (il reste
/// raccordé en douceur) ; un ouvrage d'art (pont, tranchée couverte) sera alors le bon outil.
pub const TALUS_MAX_M: f64 = 120.0;
/// Accotement terrassé de chaque côté de l'emprise (m), au moins : voir [`banquette`].
pub const BANQUETTE_M: f64 = 1.0;

/// Accotement plat réellement terrassé de chaque côté de l'emprise sur un relief de pas `resolution` (m) : au moins
/// la diagonale d'une maille. Le terrain affiché est fait de triangles entre échantillons ; si un échantillon de talus
/// (plus haut que la route en déblai) est sommet d'un triangle qui passe sous la chaussée, ce triangle remonte au
/// travers de la route (bandes de terrain sur la chaussée dans les pentes). Avec cet accotement, tout triangle qui
/// touche l'emprise n'a que des sommets à l'altitude de la route.
pub fn banquette(resolution: f64) -> f64 {
    BANQUETTE_M.max(resolution * std::f64::consts::SQRT_2)
}
/// Côté des blocs de terrain recalculés ensemble (échantillons) : 32 × 4 m = 128 m sur une carte à 4 m.
pub const BLOC_TERRAIN: usize = 32;

/// Portée maximale du terrassement d'une route de cette classe autour de son axe (m) : au-delà, le terrain final
/// est le relief source.
pub fn portee_terrassement(profils: &TableProfils, classe: mcf_geo::ClasseRoute, resolution: f64) -> f64 {
    profils.get(classe).emprise_m() * 0.5 + banquette(resolution) + TALUS_MAX_M
}

/// Portée des talus propres d'un carrefour au-delà de son accotement (m). Courte : plus loin, ce sont ses bras qui
/// terrassent. (Portée de 120 m mesurée : le plan incliné prolongé relevait du terrain que la route laissait
/// naturel, jusqu'à une paroi de 76° à 30 m du carrefour sur une pente de 30 %.)
pub const TALUS_CARREFOUR_M: f64 = 30.0;

/// Portée du terrassement autour de l'emprise d'un carrefour (m) : son plateau, son accotement, puis ses talus.
pub fn portee_carrefour(resolution: f64) -> f64 {
    banquette(resolution) + TALUS_CARREFOUR_M
}

/// Terrain d'un échantillon `p` autour d'un carrefour (emprise `poly`, fermée dans `anneau`, de centre `c` et rayon
/// `r`) de plan `plan`, sur le terrain naturel `h_src` : `(clé, altitude)`, ou `None` s'il n'est pas touché ou si
/// sa clé n'atteint pas le `seuil` des candidats déjà retenus. La clé est la distance au bord de la
/// partie plate, comme pour les routes. Dans l'emprise : le plateau (toujours prioritaire) ; autour : accotement plat
/// puis talus, comme le long d'une route (le plateau ne se termine plus par une marche verticale dans une pente).
#[allow(clippy::too_many_arguments)]
#[inline]
fn cellule_carrefour(
    p: P2,
    poly: &[P2],
    anneau: &[P2],
    c: P2,
    r: f64,
    plan: &PlanCarrefour,
    h_src: f64,
    banq: f64,
    seuil: f32,
) -> Option<(f32, f32)> {
    let h = plan.altitude(p);
    if mcf_geo::polygone::contient(poly, p) {
        return Some((f32::NEG_INFINITY, h as f32));
    }
    // Borne basse bon marché avant la distance exacte au contour.
    let borne = distance(p, c) - r;
    if borne > banq + TALUS_CARREFOUR_M || ((borne - banq) as f32) >= seuil {
        return None;
    }
    let d = mcf_geo::distance_polyligne(p, anneau);
    if d > banq + TALUS_CARREFOUR_M || ((d - banq) as f32) >= seuil {
        return None;
    }
    let hh = if d <= banq {
        h
    } else {
        talus_jusqua(h_src, h, d - banq, TALUS_CARREFOUR_M)?
    };
    Some(((d - banq) as f32, hh as f32))
}

impl Relief {
    /// Blocs de terrain ([`BLOC_TERRAIN`]) qui touchent le rectangle `(min, max)` (m).
    pub fn blocs_rectangle(&self, a: P2, b: P2) -> Vec<(usize, usize)> {
        if self.nx == 0 || self.nz == 0 || !(a[0] <= b[0] && a[1] <= b[1]) {
            return Vec::new();
        }
        let f = |v: f64, o: f64, n: usize| (((v - o) / self.resolution).floor().max(0.0) as usize).min(n);
        let g =
            |v: f64, o: f64, n: usize| ((((v - o) / self.resolution).ceil() + 1.0).max(0.0) as usize).min(n);
        let z = Zone {
            x0: f(a[0], self.origine[0], self.nx),
            z0: f(a[1], self.origine[1], self.nz),
            x1: g(b[0], self.origine[0], self.nx),
            z1: g(b[1], self.origine[1], self.nz),
        };
        if z.vide() {
            return Vec::new();
        }
        let (bx0, bz0) = (z.x0 / BLOC_TERRAIN, z.z0 / BLOC_TERRAIN);
        let (bx1, bz1) = (z.x1.div_ceil(BLOC_TERRAIN), z.z1.div_ceil(BLOC_TERRAIN));
        (bz0..bz1)
            .flat_map(|bz| (bx0..bx1).map(move |bx| (bx, bz)))
            .collect()
    }

    /// Échantillons d'un bloc de terrain.
    pub fn zone_bloc_terrain(&self, (bx, bz): (usize, usize)) -> Zone {
        Zone {
            x0: (bx * BLOC_TERRAIN).min(self.nx),
            z0: (bz * BLOC_TERRAIN).min(self.nz),
            x1: ((bx + 1) * BLOC_TERRAIN).min(self.nx),
            z1: ((bz + 1) * BLOC_TERRAIN).min(self.nz),
        }
    }

    /// Rectangle `(min, max)` (m) couvert par une zone d'échantillons non vide.
    pub fn rectangle_zone(&self, z: Zone) -> [P2; 2] {
        [
            self.position(z.x0, z.z0),
            self.position(z.x1.saturating_sub(1).max(z.x0), z.z1.saturating_sub(1).max(z.z0)),
        ]
    }
}

/// Largeur du fondu entre terrassements voisins (m) : là où deux routes (ou une route et un carrefour) se disputent
/// un échantillon à moins de `FONDU_M` d'écart de distance, leurs terrains se mélangent au lieu de basculer de l'un à
/// l'autre. Sans fondu, la bissectrice de deux bras d'un carrefour en pente faisait un pli (pente de 1,84 entre deux
/// échantillons voisins mesurée sur une pente de 30 %).
pub const FONDU_M: f64 = 8.0;

/// Terrassements retenus par échantillon : les bras de part et d'autre d'une bissectrice et le carrefour lui-même
/// se disputent le coin entre deux bras. Avec deux places seulement, la paire retenue changeait d'un échantillon à
/// l'autre près du carrefour : nouvelle cassure.
const PLACES: usize = 3;

/// Les terrassements les plus proches d'un échantillon, de sources différentes (tronçon ou carrefour), triés : clé
/// (distance au bord de la plate-forme, négative dessus), altitude proposée, source. Le plus proche décide ; les
/// autres ne comptent que s'ils sont presque aussi proches (voir [`Candidats::hauteur`]).
#[derive(Debug, Clone, Copy)]
struct Candidats {
    k: [f32; PLACES],
    h: [f32; PLACES],
    s: [u32; PLACES],
}

impl Candidats {
    const VIDE: Self = Self {
        k: [f32::INFINITY; PLACES],
        h: [0.0; PLACES],
        s: [u32::MAX; PLACES],
    };

    /// Clé en dessous de laquelle un terrassement de la source `s` change quelque chose. Une autre source trop loin
    /// du plus proche (au-delà du fondu) ne sert à rien : élaguée sans calculer son altitude.
    #[inline]
    fn seuil(&self, s: u32) -> f32 {
        match self.s.iter().position(|&x| x == s) {
            Some(i) => self.k[i],
            None => self.k[PLACES - 1].min(self.k[0] + FONDU_M as f32),
        }
    }

    /// Retient un terrassement admis (`k < seuil(s)`), en gardant l'ordre des clés.
    #[inline]
    fn inserer(&mut self, s: u32, k: f32, h: f32) {
        let mut i = self.s.iter().position(|&x| x == s).unwrap_or(PLACES - 1);
        (self.k[i], self.h[i], self.s[i]) = (k, h, s);
        while i > 0 && self.k[i] < self.k[i - 1] {
            self.k.swap(i, i - 1);
            self.h.swap(i, i - 1);
            self.s.swap(i, i - 1);
            i -= 1;
        }
    }

    /// Altitude retenue, `None` si aucun terrassement n'atteint l'échantillon. Sur une plate-forme (clé ≤ 0) : celle
    /// de la plate-forme, exactement (jamais de terrain sur la chaussée). Ailleurs, moyenne pondérée : poids 1 pour le
    /// plus proche, décroissant en douceur avec l'écart de clé, nul au-delà du fondu. À égale distance (bissectrice),
    /// moitié-moitié ; la moyenne ne dépend pas de l'ordre, donc pas de saut quand le plus proche change. La largeur
    /// du fondu se réduit près du bord de la plate-forme (pas plus que la distance à ce bord).
    #[inline]
    fn hauteur(&self) -> Option<f32> {
        let k0 = self.k[0];
        if k0 == f32::INFINITY {
            return None;
        }
        if k0 <= 0.0 {
            return Some(self.h[0]);
        }
        let largeur = (FONDU_M as f32).min(k0);
        let (mut somme, mut poids) = (self.h[0], 1.0);
        for i in 1..PLACES {
            let t = (self.k[i] - k0) / largeur;
            if t >= 1.0 {
                break;
            }
            let w = 1.0 - t * t * (3.0 - 2.0 * t);
            somme += w * self.h[i];
            poids += w;
        }
        Some(somme / poids)
    }
}

/// Un morceau de terrassement : 16 m au plus d'un tronçon, ou un carrefour.
enum Forme<'a> {
    Route {
        a: P2,
        b: P2,
        da: f64,
        db: f64,
        /// Demi-largeur de la plate-forme (emprise + accotement).
        w: f64,
        portee: f64,
        profil: &'a ProfilLong,
    },
    Carrefour {
        poly: &'a [P2],
        anneau: Vec<P2>,
        c: P2,
        r: f64,
        plan: PlanCarrefour,
    },
}

struct Morceau<'a> {
    /// Source (tronçon ou carrefour) : deux morceaux d'une même source ne se fondent pas entre eux.
    source: u32,
    /// Échantillons atteints.
    zone: Zone,
    forme: Forme<'a>,
}

/// Morceaux de terrassement du réseau, dans un ordre fixe (tronçons puis carrefours) : le calcul complet et le calcul
/// par blocs les appliquent dans le même ordre, donc donnent le même terrain.
fn morceaux<'a>(
    source: &Relief,
    geo: &'a GeoReseau,
    alt: &'a AltitudesReseau,
    profils: &TableProfils,
) -> Vec<Morceau<'a>> {
    let banq = banquette(source.resolution);
    let mut v = Vec::new();
    let mut s: u32 = 0;
    for (id, g) in &geo.troncons {
        s += 1;
        let Some(profil) = alt.troncons.get(id) else {
            continue;
        };
        let w = profils.get(g.classe).emprise_m() * 0.5 + banq;
        let portee = w + TALUS_MAX_M;
        let mut abscisse = 0.0;
        for seg in g.axe.windows(2) {
            let l = distance(seg[0], seg[1]);
            // Morceaux de 16 m au plus : rectangles englobants petits même pour une longue ligne droite.
            let n = ((l / 16.0).ceil() as usize).max(1);
            for k in 0..n {
                let (t0, t1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
                let a = [
                    seg[0][0] + (seg[1][0] - seg[0][0]) * t0,
                    seg[0][1] + (seg[1][1] - seg[0][1]) * t0,
                ];
                let b = [
                    seg[0][0] + (seg[1][0] - seg[0][0]) * t1,
                    seg[0][1] + (seg[1][1] - seg[0][1]) * t1,
                ];
                let (da, db) = (abscisse + l * t0, abscisse + l * t1);
                // Sous un pont provisoire : pas de terrassement (sinon une digue se bâtit dans la mer).
                if profil.ponts.iter().any(|p| da >= p[0] && db <= p[1]) {
                    continue;
                }
                let c = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                v.push(Morceau {
                    source: s,
                    zone: source.zone_disque(c, distance(a, b) * 0.5 + portee),
                    forme: Forme::Route {
                        a,
                        b,
                        da,
                        db,
                        w,
                        portee,
                        profil,
                    },
                });
            }
            abscisse += l;
        }
    }
    for (id, n) in &geo.noeuds {
        s += 1;
        let poly = &n.carrefour.emprise;
        let Some(&plan) = alt.plans.get(id) else { continue };
        if poly.is_empty() {
            continue;
        }
        let c = mcf_geo::polygone::centroide(poly);
        let r = poly.iter().map(|p| distance(*p, c)).fold(0.0, f64::max);
        let mut anneau = poly.clone();
        anneau.push(poly[0]);
        v.push(Morceau {
            source: s,
            zone: source.zone_disque(c, r + banq + TALUS_CARREFOUR_M),
            forme: Forme::Carrefour {
                poly,
                anneau,
                c,
                r,
                plan,
            },
        });
    }
    v
}

/// Échantillons en cours de calcul, avec leurs candidats.
trait Tampon {
    /// Visite les échantillons de `zone` tenus par le tampon.
    fn visiter(&mut self, zone: Zone, f: impl FnMut(usize, usize, &mut Candidats));
}

/// Blocs à refaire (calcul partiel), avec leurs candidats.
struct Blocs(std::collections::HashMap<(usize, usize), (Zone, Vec<Candidats>)>);

impl Tampon for Blocs {
    fn visiter(&mut self, zone: Zone, mut f: impl FnMut(usize, usize, &mut Candidats)) {
        if zone.vide() {
            return;
        }
        for bz in zone.z0 / BLOC_TERRAIN..zone.z1.div_ceil(BLOC_TERRAIN) {
            for bx in zone.x0 / BLOC_TERRAIN..zone.x1.div_ceil(BLOC_TERRAIN) {
                let Some((zb, v)) = self.0.get_mut(&(bx, bz)) else {
                    continue;
                };
                let w = zb.x1 - zb.x0;
                for iz in zone.z0.max(zb.z0)..zone.z1.min(zb.z1) {
                    for ix in zone.x0.max(zb.x0)..zone.x1.min(zb.x1) {
                        f(ix, iz, &mut v[(iz - zb.z0) * w + (ix - zb.x0)]);
                    }
                }
            }
        }
    }
}

/// Bande de lignes entières (calcul complet) : la mémoire des candidats reste bornée sur une grande carte.
struct Bande {
    z0: usize,
    z1: usize,
    nx: usize,
    c: Vec<Candidats>,
}

impl Tampon for Bande {
    fn visiter(&mut self, zone: Zone, mut f: impl FnMut(usize, usize, &mut Candidats)) {
        let nx = self.nx;
        for iz in zone.z0.max(self.z0)..zone.z1.min(self.z1) {
            let ligne = &mut self.c[(iz - self.z0) * nx..(iz - self.z0 + 1) * nx];
            let x1 = zone.x1.min(nx);
            for (ix, c) in ligne.iter_mut().enumerate().take(x1).skip(zone.x0) {
                f(ix, iz, c);
            }
        }
    }
}

/// Applique un morceau aux échantillons du tampon.
#[inline]
fn appliquer(m: &Morceau<'_>, source: &Relief, tampon: &mut impl Tampon) {
    // Copies locales : la boucle par échantillon ne relit rien à travers des références.
    let (nx, res, o) = (source.nx, source.resolution, source.origine);
    let banq = banquette(res);
    let h_source: &[f32] = &source.h;
    let s = m.source;
    match &m.forme {
        &Forme::Route {
            a,
            b,
            da,
            db,
            w,
            portee,
            profil,
        } => tampon.visiter(m.zone, |ix, iz, cand| {
            let p = [o[0] + ix as f64 * res, o[1] + iz as f64 * res];
            let (q, t) = projection(p, a, b);
            let d = distance(p, q);
            // Clé de priorité : distance au bord de la plate-forme (négative dessus), la même pour les carrefours
            // (voir `cellule_carrefour`) : la chaussée l'emporte toujours sur un accotement voisin.
            let k = (d - w) as f32;
            if d > portee || k >= cand.seuil(s) {
                return;
            }
            // Échantillon en face d'un pont provisoire (abscisse projetée sur la droite du morceau, sans borne) :
            // ni plate-forme ni talus. Sinon le talus d'une culée (portée jusqu'à `TALUS_MAX_M`) remplit le chenal.
            if !profil.ponts.is_empty() {
                let ab = [b[0] - a[0], b[1] - a[1]];
                let l2 = ab[0] * ab[0] + ab[1] * ab[1];
                if l2 > 0.0 {
                    let u = ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2;
                    let abscisse = da + (db - da) * u;
                    if profil.ponts.iter().any(|q| abscisse > q[0] && abscisse < q[1]) {
                        return;
                    }
                }
            }
            let route = profil.altitude(da + (db - da) * t) + profil.devers(p);
            let h = if d <= w {
                route
            } else {
                // Terrain laissé naturel : la route proche le revendique quand même. Sinon une route plus lointaine
                // imposait ici son talus, juste à côté d'échantillons que la proche tenait : paroi de 76° mesurée sur
                // une pente de 30 %.
                let h_src = f64::from(h_source[iz * nx + ix]);
                talus(h_src, route, d - w).unwrap_or(h_src)
            };
            cand.inserer(s, k, h as f32);
        }),
        Forme::Carrefour {
            poly,
            anneau,
            c,
            r,
            plan,
        } => tampon.visiter(m.zone, |ix, iz, cand| {
            let p = [o[0] + ix as f64 * res, o[1] + iz as f64 * res];
            let h_src = f64::from(h_source[iz * nx + ix]);
            if let Some((k, h)) = cellule_carrefour(p, poly, anneau, *c, *r, plan, h_src, banq, cand.seuil(s))
            {
                cand.inserer(s, k, h);
            }
        }),
    }
}

/// Refait le terrain final sur les blocs donnés seulement ([`BLOC_TERRAIN`]) : `sortie` y devient exactement ce que
/// donnerait [`terrain_final`] ; ailleurs, rien n'est touché.
pub fn terrain_final_partiel(
    source: &Relief,
    geo: &GeoReseau,
    alt: &AltitudesReseau,
    profils: &TableProfils,
    sortie: &mut Relief,
    blocs: &std::collections::BTreeSet<(usize, usize)>,
) {
    let mut table = std::collections::HashMap::new();
    for &b in blocs {
        let z = source.zone_bloc_terrain(b);
        if z.vide() {
            continue;
        }
        sortie.coller(z, &source.copier(z));
        table.insert(b, (z, vec![Candidats::VIDE; (z.x1 - z.x0) * (z.z1 - z.z0)]));
    }
    if table.is_empty() {
        return;
    }
    let mut tampon = Blocs(table);
    for m in &morceaux(source, geo, alt, profils) {
        appliquer(m, source, &mut tampon);
    }
    let nx = source.nx;
    for (z, v) in tampon.0.values() {
        let w = z.x1 - z.x0;
        for (j, c) in v.iter().enumerate() {
            if let Some(h) = c.hauteur() {
                sortie.h[(z.z0 + j / w) * nx + z.x0 + j % w] = h;
            }
        }
    }
}

/// Lignes d'une bande du calcul complet : 4 blocs (512 m sur une carte à 4 m, 37 Mo de candidats sur 32 km).
const LIGNES_BANDE: usize = BLOC_TERRAIN * 4;
/// Fils du calcul complet au plus (une bande de candidats en mémoire par fil).
const FILS_TERRAIN: usize = 8;

/// Terrain final : relief source terrassé sous les routes (plat en travers, talus à 1 pour 3) et sous les
/// carrefours, fondu entre terrassements voisins ([`FONDU_M`]). Calculé par bandes de lignes indépendantes, réparties
/// sur plusieurs fils.
pub fn terrain_final(
    source: &Relief,
    geo: &GeoReseau,
    alt: &AltitudesReseau,
    profils: &TableProfils,
) -> Relief {
    let mut sortie = source.clone();
    let morceaux = morceaux(source, geo, alt, profils);
    let (nx, nz) = (source.nx, source.nz);
    if nx == 0 || nz == 0 {
        return sortie;
    }
    let mut par_bande: Vec<Vec<usize>> = vec![Vec::new(); nz.div_ceil(LIGNES_BANDE)];
    for (i, m) in morceaux.iter().enumerate() {
        if m.zone.vide() {
            continue;
        }
        for liste in &mut par_bande[m.zone.z0 / LIGNES_BANDE..=(m.zone.z1 - 1) / LIGNES_BANDE] {
            liste.push(i);
        }
    }
    // Chaque bande écrit ses propres lignes de la sortie : aucun partage entre fils.
    let travaux: Vec<(usize, &mut [f32], &Vec<usize>)> = sortie
        .h
        .chunks_mut(LIGNES_BANDE * nx)
        .zip(&par_bande)
        .enumerate()
        .filter(|(_, (_, liste))| !liste.is_empty())
        .map(|(b, (lignes, liste))| (b, lignes, liste))
        .collect();
    let fils = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, FILS_TERRAIN)
        .min(travaux.len().max(1));
    let file = std::sync::Mutex::new(travaux);
    let morceaux = &morceaux;
    std::thread::scope(|portee| {
        for _ in 0..fils {
            portee.spawn(|| {
                let mut bande = Bande {
                    z0: 0,
                    z1: 0,
                    nx,
                    c: Vec::new(),
                };
                loop {
                    // Un fil qui a paniqué n'invalide pas la file (simple pile de travaux).
                    let travail = file
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .pop();
                    let Some((b, lignes, liste)) = travail else {
                        break;
                    };
                    bande.z0 = b * LIGNES_BANDE;
                    bande.z1 = ((b + 1) * LIGNES_BANDE).min(nz);
                    bande.c.clear();
                    bande.c.resize((bande.z1 - bande.z0) * nx, Candidats::VIDE);
                    for &i in liste {
                        appliquer(&morceaux[i], source, &mut bande);
                    }
                    for (h, c) in lignes.iter_mut().zip(&bande.c) {
                        if let Some(v) = c.hauteur() {
                            *h = v;
                        }
                    }
                }
            });
        }
    });
    sortie
}

/// Talus d'une route à `ecart` m du bord de sa plate-forme (altitude `route`), sur un terrain naturel `h_src` : le
/// terrain naturel est gardé, seulement **borné** par la pente du talus ([`TALUS`] : 1 pour 3) depuis le bord, avec
/// une butée douce (ni arête au pied, ni marche au sommet). La borne s'élargit jusqu'à ne plus rien contraindre à
/// [`TALUS_MAX_M`]. `None` : le terrain naturel n'est (presque) pas touché ici, une autre route peut le contraindre.
///
/// Croissante en `h_src` : abaisser le relief n'élève jamais le terrain final (l'ancienne règle élargissait le
/// talus avec la profondeur creusée, et ramenait le terrain vers la route : creuser à côté d'une route en remblai le
/// faisait monter).
#[inline]
fn talus(h_src: f64, route: f64, ecart: f64) -> Option<f64> {
    talus_jusqua(h_src, route, ecart, TALUS_MAX_M)
}

/// [`talus`] dont la borne s'élargit jusqu'à ne plus rien contraindre à `portee` m (au lieu de [`TALUS_MAX_M`]).
#[inline]
fn talus_jusqua(h_src: f64, route: f64, ecart: f64, portee: f64) -> Option<f64> {
    let reste = 1.0 - ecart / portee;
    if reste <= 0.0 {
        return None;
    }
    let borne = ecart / TALUS / reste;
    let x = h_src - route;
    if borne <= 1e-9 {
        return Some(route);
    }
    let t = x / borne;
    if t.abs() <= 0.3 {
        return None;
    }
    // Butée douce : x / (1 + t⁴)^¼, ≈ x loin de la borne, tend vers ± borne au-delà.
    let t2 = t * t;
    Some(route + x / (1.0 + t2 * t2).sqrt().sqrt())
}

fn projection(p: P2, a: P2, b: P2) -> (P2, f64) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    if l2 <= f64::EPSILON {
        return (a, 0.0);
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
    ([a[0] + d[0] * t, a[1] + d[1] * t], t)
}

/// Segment de courbe de niveau, avec son altitude.
pub type Courbe = (P2, P2, f64);

/// Courbes de niveau tous les `intervalle` mètres, calculées sur une grille sous-échantillonnée d'un facteur `pas`
/// (carrés en marche).
pub fn courbes_de_niveau(r: &Relief, intervalle: f64, pas: usize) -> Vec<Courbe> {
    courbes_de_niveau_zone(
        r,
        intervalle,
        pas,
        Zone {
            x0: 0,
            z0: 0,
            x1: r.nx,
            z1: r.nz,
        },
    )
}

/// Comme [`courbes_de_niveau`], pour les seules cellules dont le coin bas commence dans `[x0, x1) × [z0, z1)` : des
/// zones qui se partagent la grille donnent ensemble exactement les courbes de toute la grille.
pub fn courbes_de_niveau_zone(r: &Relief, intervalle: f64, pas: usize, zone: Zone) -> Vec<Courbe> {
    let pas = pas.max(1);
    let mut v = Vec::new();
    if r.nx < 2 || r.nz < 2 || intervalle <= 0.0 {
        return v;
    }
    let mut iz = zone.z0.div_ceil(pas) * pas;
    while iz + pas < r.nz && iz < zone.z1 {
        let mut ix = zone.x0.div_ceil(pas) * pas;
        while ix + pas < r.nx && ix < zone.x1 {
            let coins = [(ix, iz), (ix + pas, iz), (ix + pas, iz + pas), (ix, iz + pas)];
            let h: Vec<f64> = coins
                .iter()
                .map(|&(x, z)| f64::from(r.h[r.index(x, z)]))
                .collect();
            let p: Vec<P2> = coins.iter().map(|&(x, z)| r.position(x, z)).collect();
            let (lo, hi) = h.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| {
                (a.min(x), b.max(x))
            });
            let mut niveau = (lo / intervalle).ceil() * intervalle;
            while niveau <= hi {
                let mut pts: Vec<P2> = Vec::with_capacity(4);
                for k in 0..4 {
                    let (a, b) = (k, (k + 1) % 4);
                    if (h[a] < niveau) != (h[b] < niveau) {
                        let t = (niveau - h[a]) / (h[b] - h[a]);
                        pts.push([
                            p[a][0] + (p[b][0] - p[a][0]) * t,
                            p[a][1] + (p[b][1] - p[a][1]) * t,
                        ]);
                    }
                }
                if pts.len() >= 2 {
                    v.push((pts[0], pts[1], niveau));
                }
                if pts.len() == 4 {
                    v.push((pts[2], pts[3], niveau));
                }
                niveau += intervalle;
            }
            ix += pas;
        }
        iz += pas;
    }
    v
}

/// Couleur de plan d'un point du terrain : teinte hypsométrique et estompage (lumière du nord-ouest).
pub fn couleur_plan(h: f64, normale: [f64; 3], eau: Option<f64>) -> [f32; 3] {
    if let Some(e) = eau
        && h < e
    {
        let profondeur = ((e - h) / 20.0).clamp(0.0, 1.0) as f32;
        return [
            0.55 - 0.2 * profondeur,
            0.72 - 0.2 * profondeur,
            0.88 - 0.1 * profondeur,
        ];
    }
    let paliers: [(f64, [f32; 3]); 5] = [
        (0.0, [0.78, 0.86, 0.68]),
        (40.0, [0.86, 0.88, 0.66]),
        (100.0, [0.88, 0.80, 0.62]),
        (200.0, [0.80, 0.70, 0.58]),
        (400.0, [0.95, 0.95, 0.95]),
    ];
    let mut c = paliers[0].1;
    for w in paliers.windows(2) {
        if h >= w[0].0 {
            let t = ((h - w[0].0) / (w[1].0 - w[0].0)).clamp(0.0, 1.0) as f32;
            c = [0, 1, 2].map(|k| w[0].1[k] + (w[1].1[k] - w[0].1[k]) * t);
        }
    }
    let lumiere = [-0.5f64, 0.7, -0.5];
    let l = (lumiere[0] * lumiere[0] + lumiere[1] * lumiere[1] + lumiere[2] * lumiere[2]).sqrt();
    let ombre =
        ((normale[0] * lumiere[0] + normale[1] * lumiere[1] + normale[2] * lumiere[2]) / l).clamp(0.0, 1.0);
    let f = (0.55 + 0.6 * ombre) as f32;
    c.map(|x| (x * f).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometrie;
    use crate::reseau::Reseau;
    use mcf_geo::ClasseRoute;

    /// Le talus est croissant en terrain naturel (abaisser ne fait jamais monter), part de la route au bord, rend le
    /// terrain naturel au loin et ne dépasse jamais la pente de 1 pour 3.
    #[test]
    fn talus_monotone_et_borne() {
        let route = 70.0;
        for ecart in [0.5, 2.0, 5.0, 15.0, 40.0, 90.0, 119.0] {
            let mut avant = f64::MIN;
            for k in 0..=400 {
                let h_src = 20.0 + f64::from(k) * 0.25;
                let h = talus(h_src, route, ecart).unwrap_or(h_src);
                assert!(h >= avant - 1e-9, "écart {ecart} : {h_src} donne {h} < {avant}");
                assert!(
                    (h - route).abs() <= ecart / TALUS / (1.0 - ecart / TALUS_MAX_M) + 1e-9,
                    "pente dépassée"
                );
                avant = h;
            }
        }
        assert!((talus(10.0, 70.0, 1e-12).expect("bord") - 70.0).abs() < 1e-9);
        assert!(talus(10.0, 70.0, TALUS_MAX_M).is_none());
    }

    fn m() -> Manifeste {
        Manifeste::nouveau("t", 256.0)
    }

    #[test]
    fn maillage_adaptatif_suit_bosse_et_creux_sans_densifier_le_plat() {
        use mcf_geo::{ClasseRoute, NatureBande, distance};
        let mut m = Manifeste::nouveau("ruban", 512.);
        m.resolution_relief_m = 4.;
        let mut reseau = crate::Reseau::default();
        let ids = reseau
            .tracer(ClasseRoute::Rue, &[[-200., 0.], [200., 0.]], 0., &m)
            .expect("rue");
        let geo = crate::geometrie::calculer(&reseau, &m.profils);
        let g = &geo.troncons[&ids[0]];
        for amplitude in [0., 8., -8.] {
            let mut src = Relief::plat(&m, 12.);
            for iz in 0..src.nz {
                for ix in 0..src.nx {
                    let p = src.position(ix, iz);
                    let i = src.index(ix, iz);
                    src.h[i] = (12. + amplitude * (-0.5 * (p[0] / 60.).powi(2)).exp()) as f32;
                }
            }
            let alt = altitudes_reseau(&reseau, &geo, &src, &m.profils, None);
            let long = &alt.troncons[&ids[0]];
            let (bandes, h) = long.bandes_adaptees(g, m.profils.get(g.classe));
            let b = bandes
                .iter()
                .find(|b| b.nature == NatureBande::Chaussee)
                .expect("chaussée");
            if amplitude == 0. {
                assert_eq!(h.len(), 2, "une droite plate reste à quatre sommets");
            } else {
                assert!(
                    h.len() < long.h.len() / 2,
                    "échantillonnage adaptatif : {} / {}",
                    h.len(),
                    long.h.len()
                );
            }
            let centres: Vec<_> = b
                .gauche
                .iter()
                .zip(&b.droite)
                .map(|(a, b)| [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.])
                .collect();
            let mut s = 0.;
            let mut pire: f64 = 0.;
            for (i, w) in centres.windows(2).enumerate() {
                let l = distance(w[0], w[1]);
                for k in 0..=100 {
                    let t = k as f64 / 100.;
                    pire = pire.max((h[i] + (h[i + 1] - h[i]) * t - long.altitude(s + l * t)).abs());
                }
                s += l;
            }
            assert!(pire <= 0.020001, "écart vertical {pire}");
            assert_eq!(b.gauche[0], g.bandes[0].gauche[0]);
            assert_eq!(b.droite.last(), g.bandes[0].droite.last());
        }
    }

    #[test]
    fn maillage_adaptatif_conserve_les_onglets_et_coupes_courbes() {
        let m = Manifeste::nouveau("virage", 512.);
        let mut r = crate::Reseau::default();
        r.tracer(
            mcf_geo::ClasseRoute::Rue,
            &[[-100., 0.], [0., 0.], [0., 100.]],
            0.,
            &m,
        )
        .expect("virage");
        let geo = crate::geometrie::calculer(&r, &m.profils);
        let src = Relief::plat(&m, 12.);
        let alt = altitudes_reseau(&r, &geo, &src, &m.profils, None);
        for (id, g) in &geo.troncons {
            let (b, h) = alt.troncons[id].bandes_adaptees(g, m.profils.get(g.classe));
            assert_eq!(
                b, g.bandes,
                "les bords horizontaux et les onglets restent inchangés"
            );
            assert!(h.iter().all(|v| (*v - 12.).abs() < 1e-9));
        }
    }

    #[test]
    fn interpolation_et_pinceaux() {
        let m = m();
        let mut r = Relief::plat(&m, 10.0);
        assert_eq!(r.hauteur([3.3, -7.1]), 10.0);
        let z = r.pinceau(Pinceau::Lever, [0.0, 0.0], 10.0, 5.0, 0.0, 1, (-64.0, 448.0));
        assert!((r.hauteur([0.0, 0.0]) - 15.0).abs() < 1e-4);
        assert_eq!(r.hauteur([20.0, 0.0]), 10.0);
        let avant = r.copier(z);
        r.pinceau(Pinceau::Aplanir, [0.0, 0.0], 10.0, 1.0, 10.0, 1, (-64.0, 448.0));
        assert!((r.hauteur([0.0, 0.0]) - 10.0).abs() < 1e-4);
        r.coller(z, &avant);
        assert!((r.hauteur([0.0, 0.0]) - 15.0).abs() < 1e-4);
        r.pinceau(Pinceau::Lever, [0.0, 0.0], 10.0, 1e6, 0.0, 1, (-64.0, 448.0));
        assert_eq!(r.hauteur([0.0, 0.0]), 448.0);
    }

    #[test]
    fn route_terrassee_sur_une_pente() {
        let m = m();
        let mut src = Relief::plat(&m, 0.0);
        // Pente de 20 % vers +X.
        for iz in 0..src.nz {
            for ix in 0..src.nx {
                let p = src.position(ix, iz);
                let i = src.index(ix, iz);
                src.h[i] = (p[0] * 0.2 + 30.0) as f32;
            }
        }
        let mut res = Reseau::default();
        res.tracer(ClasseRoute::Avenue, &[[-100.0, 0.0], [100.0, 0.0]], 2.0, &m)
            .expect("route");
        let geo = geometrie::calculer(&res, &m.profils);
        let alt = altitudes_reseau(&res, &geo, &src, &m.profils, None);
        let profil = alt.troncons.values().next().expect("profil");
        // La route suit le relief (20 %) : la pente de l'avenue (6 %) n'est pas imposée, elle est signalée.
        for (i, h) in profil.h.iter().enumerate() {
            // Hors des bouts (impasses : altitude moyennée sur ±5 m, au bord de la carte).
            let x = -100.0 + i as f64 * profil.pas;
            if x.abs() < 80.0 {
                assert!((h - (x * 0.2 + 30.0)).abs() < 0.05, "{h} à x = {x}");
            }
        }
        assert_eq!(profil.trop_raide.len(), 1, "{:?}", profil.trop_raide);
        let fin = terrain_final(&src, &geo, &alt, &m.profils);
        // Plat en travers dans l'emprise.
        let (a, b) = (fin.hauteur([10.0, -11.0]), fin.hauteur([10.0, 11.0]));
        assert!((a - b).abs() < 0.05, "{a} / {b}");
        assert!((a - profil.altitude(110.0)).abs() < 0.05);
        // Loin de la route : terrain d'origine.
        assert_eq!(fin.hauteur([10.0, 100.0]), src.hauteur([10.0, 100.0]));
    }

    /// Carrefour sur une pente de 30 % : pas de terrain au-dessus de la chaussée (sur toute sa largeur, jusqu'à
    /// la diagonale d'une maille au-delà), pas de marche entre le plateau et ses bras, et le terrain autour du plateau
    /// reste talutée (pas de paroi verticale).
    #[test]
    fn carrefour_sur_une_pente_sans_marche_ni_terrain_sur_la_chaussee() {
        let m = m();
        let mut src = Relief::plat(&m, 0.0);
        for iz in 0..src.nz {
            for ix in 0..src.nx {
                let p = src.position(ix, iz);
                let i = src.index(ix, iz);
                src.h[i] = (p[0] * 0.3 + 60.0) as f32;
            }
        }
        let mut res = Reseau::default();
        res.tracer(ClasseRoute::Rue, &[[-100.0, 0.0], [100.0, 0.0]], 2.0, &m)
            .expect("rue");
        res.tracer(ClasseRoute::Rue, &[[0.0, -100.0], [0.0, 100.0]], 2.0, &m)
            .expect("rue en travers");
        let geo = geometrie::calculer(&res, &m.profils);
        let alt = altitudes_reseau(&res, &geo, &src, &m.profils, None);
        let fin = terrain_final(&src, &geo, &alt, &m.profils);
        // Chaque bras : profil continu (pas plus de 2 m par pas de 2 m, même au bout du plateau) et terrain sous la
        // chaussée.
        for (id, g) in &geo.troncons {
            let profil = &alt.troncons[id];
            for w in profil.h.windows(2) {
                assert!(
                    (w[1] - w[0]).abs() <= 1.0 * profil.pas + 1e-6,
                    "marche de {} m",
                    w[1] - w[0]
                );
            }
            let demi = m.profils.get(g.classe).emprise_m() * 0.5;
            // La chaussée commence à la coupe du carrefour (dedans, c'est la surface du carrefour).
            let mut d = g.recul_debut;
            while d <= g.longueur - g.recul_fin {
                let p = mcf_geo::point_a(&g.axe, d).expect("point");
                let q = mcf_geo::point_a(&g.axe, (d + 0.5).min(g.longueur)).expect("point");
                let l = distance(p, q).max(1e-9);
                let n = [-(q[1] - p[1]) / l, (q[0] - p[0]) / l];
                for o in [-demi, -demi * 0.5, 0.0, demi * 0.5, demi] {
                    let q = [p[0] + n[0] * o, p[1] + n[1] * o];
                    let (t, r) = (fin.hauteur(q), profil.altitude(d) + profil.devers(q));
                    assert!(
                        t <= r + 0.3,
                        "terrain {t} au-dessus de la route ({r}) à {d} m, écart {o}"
                    );
                }
                d += 3.0;
            }
        }
        // Autour du carrefour : pente du terrain final bornée entre échantillons voisins (talus à 1 pour 3, pente
        // naturelle de 30 % et raccord cumulés), et pas de pli sur les bissectrices des bras. Mesuré : pente 0,71
        // (0,61 hors bissectrices), cassure (dérivée seconde par maille) 0,25 sur les bissectrices, 0,20 ailleurs.
        // Avant le fondu : pente 1,84 et cassure 0,76 (bascule nette d'une route à l'autre), et avant encore 4,13 et
        // une marche verticale au bout du plateau.
        let z = fin.zone_disque([0.0, 0.0], 60.0);
        let h = |ix: usize, iz: usize| f64::from(fin.h[fin.index(ix, iz)]);
        let bissectrice = |p: P2| (p[0].abs() - p[1].abs()).abs() < 8.0;
        let (mut pente, mut ou) = (0.0, [0.0; 2]);
        let (mut cassure, mut cassure_ailleurs, mut ou_cassure) = (0.0f64, 0.0f64, [0.0; 2]);
        for iz in z.z0 + 1..z.z1 - 1 {
            for ix in z.x0 + 1..z.x1 - 1 {
                let p = fin.position(ix, iz);
                for (a, b) in [((ix + 1, iz), (ix - 1, iz)), ((ix, iz + 1), (ix, iz - 1))] {
                    let v = (h(a.0, a.1) - h(ix, iz)).abs() / fin.resolution;
                    if v > pente {
                        (pente, ou) = (v, p);
                    }
                    let c = (h(a.0, a.1) + h(b.0, b.1) - 2.0 * h(ix, iz)).abs() / fin.resolution;
                    // Hors du carrefour lui-même (ses angles sont des bissectrices aussi).
                    if bissectrice(p) && p[0].abs() > 12.0 {
                        if c > cassure {
                            (cassure, ou_cassure) = (c, p);
                        }
                    } else if !bissectrice(p) {
                        cassure_ailleurs = cassure_ailleurs.max(c);
                    }
                }
            }
        }
        assert!(pente <= 0.8, "pente de {pente:.2} en {ou:?}");
        assert!(
            cassure <= 0.35 && cassure <= cassure_ailleurs * 1.5,
            "pli de {cassure:.2} sur une bissectrice en {ou_cassure:?} (ailleurs {cassure_ailleurs:.2})"
        );
    }

    /// Route sur un chenal de mer : pont provisoire au-dessus de l'eau, fond du chenal ni terrassé ni rempli par le
    /// talus des culées (pas de digue).
    #[test]
    fn route_sur_l_eau_en_pont_provisoire_sans_digue() {
        let m = m();
        let mut src = Relief::plat(&m, 8.0);
        // Chenal de 80 m, fond à −3 m, mer à 5 m.
        for iz in 0..src.nz {
            for ix in 0..src.nx {
                let p = src.position(ix, iz);
                if p[0].abs() < 40.0 {
                    let i = src.index(ix, iz);
                    src.h[i] = -3.0;
                }
            }
        }
        let mut res = Reseau::default();
        res.tracer(ClasseRoute::Rue, &[[-120.0, 0.0], [120.0, 0.0]], 2.0, &m)
            .expect("rue sur le chenal");
        let geo = geometrie::calculer(&res, &m.profils);
        let alt = altitudes_reseau(&res, &geo, &src, &m.profils, Some(5.0));
        let profil = alt.troncons.values().next().expect("profil");
        assert_eq!(profil.ponts.len(), 1, "{:?}", profil.ponts);
        let [a, b] = profil.ponts[0];
        let milieu = profil.altitude((a + b) * 0.5);
        assert!(milieu > 5.0 + DEGAGEMENT_PONT_M - 0.3, "tablier à {milieu} m");
        // Sans eau, la route descend au fond du chenal (ancien comportement).
        let sans = altitudes_reseau(&res, &geo, &src, &m.profils, None);
        let p0 = sans.troncons.values().next().expect("profil");
        assert!(p0.ponts.is_empty() && p0.altitude((a + b) * 0.5) < 0.0);
        // Pas de digue : le fond du chenal reste au fond sous le pont.
        let fin = terrain_final(&src, &geo, &alt, &m.profils);
        // Le talus des culées ne déborde pas dans le chenal : fond intact dès 1 m de la rive.
        for x in [-38.0, -30.0, -20.0, -10.0, 0.0, 10.0, 20.0, 30.0, 38.0] {
            let fond = fin.hauteur([x, 0.0]);
            assert!(
                (fond - (-3.0)).abs() < 0.01,
                "fond sous le pont à x = {x} : {fond}"
            );
        }
        assert!(profil.trop_raide.is_empty(), "{:?}", profil.trop_raide);
    }

    /// Pente douce (6 %, sous [`PENTE_MAX_CARREFOUR`]) : poser deux rues qui se croisent ne déplace presque pas le
    /// terrain. La rue qui descend la pente le laisse intact ; celle qui la longe n'aplanit que sa largeur (pas de
    /// dévers) ; le carrefour suit la pente au lieu d'imposer un plateau.
    #[test]
    fn route_sur_pente_douce_sans_bouger_le_terrain() {
        let m = m();
        let mut src = Relief::plat(&m, 0.0);
        let pente = 0.06;
        for iz in 0..src.nz {
            for ix in 0..src.nx {
                let p = src.position(ix, iz);
                let i = src.index(ix, iz);
                src.h[i] = (p[0] * pente + 40.0) as f32;
            }
        }
        let mut res = Reseau::default();
        res.tracer(ClasseRoute::Rue, &[[-100.0, 0.0], [100.0, 0.0]], 2.0, &m)
            .expect("rue dans la pente");
        res.tracer(ClasseRoute::Rue, &[[0.0, -100.0], [0.0, 100.0]], 2.0, &m)
            .expect("rue le long de la pente");
        let geo = geometrie::calculer(&res, &m.profils);
        let alt = altitudes_reseau(&res, &geo, &src, &m.profils, None);
        let fin = terrain_final(&src, &geo, &alt, &m.profils);
        // Le plan du carrefour a la pente du terrain.
        let plan = alt
            .plans
            .values()
            .find(|p| distance(p.centre, [0.0, 0.0]) < 1.0)
            .expect("carrefour");
        assert!(
            (plan.pente[0] - pente).abs() < 0.005 && plan.pente[1].abs() < 0.005,
            "{plan:?}"
        );
        // Écart au terrain naturel : au plus la demi-largeur aplanie de la rue qui longe la pente × la pente.
        let demi = m.profils.get(ClasseRoute::Rue).emprise_m() * 0.5 + banquette(src.resolution);
        let tolere = demi * pente + 0.05;
        let mut pire: f64 = 0.0;
        for (a, b) in fin.h.iter().zip(&src.h) {
            pire = pire.max(f64::from((a - b).abs()));
        }
        assert!(
            pire <= tolere,
            "terrain déplacé de {pire:.2} m (toléré {tolere:.2})"
        );
        // Loin de la rue qui longe la pente (x > 20 m) et du bout au bord de la carte, sur la rue qui descend : terrain
        // intact.
        for x in [30.0, 60.0, 75.0] {
            for z in [-6.0, 0.0, 6.0] {
                let e = (fin.hauteur([x, z]) - src.hauteur([x, z])).abs();
                assert!(e < 0.05, "terrain déplacé de {e:.2} m en ({x}, {z})");
            }
        }
    }

    /// Case en selle (deux coins hauts en diagonale) : le maillage affiché coupe par la diagonale (x1, z0)–(x0, z1),
    /// l'interpolation bilinéaire passe 1 m plus bas au centre. `hauteur_maillage` suit les triangles.
    #[test]
    fn hauteur_du_maillage_suit_ses_triangles() {
        let m = m();
        let mut r = Relief::plat(&m, 0.0);
        let (ix, iz) = (10, 10);
        let (i10, i01) = (r.index(ix + 1, iz), r.index(ix, iz + 1));
        r.h[i10] = 2.0;
        r.h[i01] = 2.0;
        let a = r.position(ix, iz);
        let res = r.resolution;
        let centre = [a[0] + res * 0.5, a[1] + res * 0.5];
        assert!((r.hauteur(centre) - 1.0).abs() < 1e-9);
        assert!(
            (r.hauteur_maillage(centre) - 2.0).abs() < 1e-9,
            "sur la diagonale haute"
        );
        // Aux sommets, les deux coïncident.
        for q in [
            a,
            [a[0] + res, a[1]],
            [a[0], a[1] + res],
            [a[0] + res, a[1] + res],
        ] {
            assert!((r.hauteur(q) - r.hauteur_maillage(q)).abs() < 1e-9);
        }
        // Quart de case près du coin bas (x0, z0) : plan du triangle (0 + 2·tx + 2·tz).
        let q = [a[0] + res * 0.25, a[1] + res * 0.25];
        assert!((r.hauteur_maillage(q) - 1.0).abs() < 1e-9);
    }

    /// Relief ondulé : la route en suit les bosses (à peine lissées), et chaque chaussée arrive au carrefour plat à
    /// sa hauteur exacte (plus de marche entre la chaussée et le carrefour).
    #[test]
    fn route_collee_au_relief_et_carrefours_sans_marche() {
        let m = Manifeste::nouveau("t", 1024.0);
        let mut src = Relief::plat(&m, 0.0);
        let relief = |p: P2| 50.0 + 6.0 * (p[0] / 40.0).sin() + 0.08 * p[1];
        for iz in 0..src.nz {
            for ix in 0..src.nx {
                let p = src.position(ix, iz);
                let i = src.index(ix, iz);
                src.h[i] = relief(p) as f32;
            }
        }
        let mut res = Reseau::default();
        res.tracer(ClasseRoute::Rue, &[[-300.0, 0.0], [300.0, 0.0]], 2.0, &m)
            .expect("rue");
        res.tracer(ClasseRoute::Avenue, &[[37.0, -300.0], [37.0, 300.0]], 2.0, &m)
            .expect("avenue");
        let geo = geometrie::calculer(&res, &m.profils);
        let alt = altitudes_reseau(&res, &geo, &src, &m.profils, None);
        let mut carrefours = 0;
        for (id, g) in &geo.troncons {
            let (p, t) = (&alt.troncons[id], &res.troncons[id]);
            for (noeud, s) in [(t.de, g.recul_debut), (t.vers, g.longueur - g.recul_fin)] {
                if geo.noeuds[&noeud].carrefour.chaussee.is_empty() {
                    continue;
                }
                carrefours += 1;
                let q = mcf_geo::point_a(&g.axe, s).expect("point");
                let marche = (p.altitude(s) - alt.plans[&noeud].altitude(q)).abs();
                assert!(marche < 1e-6, "marche de {marche:.3} m au carrefour");
            }
            // Loin des carrefours, la chaussée colle au relief sculpté (lissage de quelques mètres seulement).
            for (i, h) in p.h.iter().enumerate() {
                let s = i as f64 * p.pas;
                if s > g.recul_debut + 40.0 && s < g.longueur - g.recul_fin - 40.0 {
                    let q = mcf_geo::point_a(&g.axe, s).expect("point");
                    let e = (h - relief(q)).abs();
                    assert!(e < 0.8, "écart de {e:.2} m au relief en {q:?}");
                }
            }
        }
        assert_eq!(carrefours, 4, "un carrefour en croix, quatre bras");
    }

    /// Une route qui traverse une colline de 40 m : talus en pente douce, pas de falaise au bord de la plate-forme.
    #[test]
    fn talus_sans_falaise_dans_une_colline() {
        let m = Manifeste::nouveau("t", 1024.0);
        let mut src = Relief::plat(&m, 0.0);
        for iz in 0..src.nz {
            for ix in 0..src.nx {
                let p = src.position(ix, iz);
                let i = src.index(ix, iz);
                let r2 = (p[0] * p[0] + p[1] * p[1]) / (120.0 * 120.0);
                src.h[i] = (40.0 * (-r2).exp()) as f32;
            }
        }
        let mut res = Reseau::default();
        res.tracer(ClasseRoute::Route, &[[-240.0, 0.0], [240.0, 0.0]], 2.0, &m)
            .expect("route");
        let geo = geometrie::calculer(&res, &m.profils);
        let alt = altitudes_reseau(&res, &geo, &src, &m.profils, None);
        let fin = terrain_final(&src, &geo, &alt, &m.profils);
        let mut pire: f64 = 0.0;
        for x in (-200..=200).step_by(4) {
            for z in (6..150).step_by(2) {
                let (a, b) = (
                    fin.hauteur([f64::from(x), f64::from(z)]),
                    fin.hauteur([f64::from(x), f64::from(z + 2)]),
                );
                pire = pire.max((b - a).abs() / 2.0);
            }
        }
        // Pente du terrain d'origine au plus ≈ 0,26 ; talus au 1/3 raccordé en S : ≈ 0,5 au plus. L'ancien talus
        // plafonné à 30 m dépassait 1 (falaise).
        assert!(pire < 0.6, "pente transversale maximale {pire:.2}");
    }

    #[test]
    fn courbes_sur_un_cone() {
        let m = m();
        let mut r = Relief::plat(&m, 0.0);
        r.pinceau(Pinceau::Lever, [0.0, 0.0], 60.0, 30.0, 0.0, 1, (-64.0, 448.0));
        let c = courbes_de_niveau(&r, 5.0, 2);
        assert!(!c.is_empty());
        assert!(c.iter().all(|(_, _, h)| h % 5.0 == 0.0 && *h > 0.0));
    }
}

//! Eau embarquée : quand une vague passe par-dessus le pavois, l'eau tombe sur le pont, y court selon la gîte et le
//! tangage, et s'évacue par les dalots (les ouvertures au ras du pont) quand la mer redescend.
//!
//! Modèle : une grille sur le pont (cases de [`PAS_M`], repère du navire), une hauteur d'eau par case, écoulement
//! d'eau peu profonde par « tuyaux virtuels » entre cases voisines (le modèle classique des jeux : stable, rapide,
//! conserve le volume). La pesanteur est prise dans le repère du navire : l'eau descend vers le bord bas quand le
//! navire gîte, et fait des vagues sur le pont quand il roule.
//! - **Entrée** par-dessus le pavois : sur les cases du bord, débit d'un déversoir
//!   (`q = C · d · √(2 g d)` par mètre de bord, `d` = hauteur de la mer au-dessus du pavois).
//! - **Sortie** par les dalots à clapet : sur les cases du bord, `q = C · s · √(2 g Δ)` par mètre de bord, `Δ` =
//!   charge de l'eau du pont au-dessus de la mer ; la mer n'entre jamais par les dalots.
//!
//! Le calcul est indépendant du rendu (il tourne aussi sur un serveur) ; le rendu (`rendu.rs`) dessine une nappe
//! d'eau sur le pont avec de l'écume là où l'eau entre ou court vite.

use bevy::prelude::*;

/// Côté d'une case (m).
pub const PAS_M: f32 = 0.25;
/// Pesanteur (m/s²).
const G: f32 = 9.81;
/// Masse volumique de l'eau de mer (kg/m³).
const RHO_EAU: f32 = 1025.0;
/// Coefficient de débit d'un déversoir à crête mince.
const C_DEVERSOIR: f32 = 0.6;
/// Ouverture des dalots et sabords de décharge par mètre de pavois (m² / m) : la règle de franc-bord demande
/// ≈ 0,7 + 0,035 L m² par bord pour un pavois de L m, soit ≈ 1,2 m² pour 14 m (0,085 m² / m).
const DALOTS_M2_PAR_M: f32 = 0.08;
/// Coefficient de débit d'un orifice.
const C_ORIFICE: f32 = 0.62;
/// Amortissement des flux d'une image à l'autre (frottement sur le pont).
const AMORTI: f32 = 0.995;
/// Stations (cases le long du bord) qui partagent une lecture de la mer : 1 m.
pub const ECHANTILLON_BORD: usize = 4;
/// Sous-pas : la stabilité demande `dt · √(g h) < PAS_M`.
const SOUS_PAS: u32 = 4;

/// Grille du pont d'un navire (repère du navire). Calculée une fois depuis le maillage.
#[derive(Debug, Clone, PartialEq)]
pub struct GrillePont {
    /// Coin (x, z) de la case (0, 0).
    pub origine: Vec2,
    /// Cases en x et en z.
    pub nx: usize,
    /// Cases en z.
    pub nz: usize,
    /// Hauteur du pont au centre de chaque case (`i + k · nx`), `None` hors du pont.
    pub pont: Vec<Option<f32>>,
    /// Hauteur du haut du pavois à chaque station `i`.
    pub pavois: Vec<f32>,
    /// La case touche le bord du pont (dalots, déversoir) : côté (−1 bâbord, +1 tribord) et z du bordé.
    pub bord: Vec<Option<(f32, f32)>>,
    /// Bords exacts du pont (z bâbord, z tribord) au centre de chaque station `i` (`NaN` sans pont) : le rendu y
    /// arrête l'eau au ras du pavois, sans marches de la grille.
    pub largeur: Vec<(f32, f32)>,
}

impl GrillePont {
    /// Centre (x, z) de la case.
    pub fn centre(&self, i: usize, k: usize) -> Vec2 {
        self.origine + Vec2::new((i as f32 + 0.5) * PAS_M, (k as f32 + 0.5) * PAS_M)
    }

    /// Grille d'après les triangles du pont (faces à peu près horizontales) et ceux de la coque (hauteur du pavois).
    pub fn depuis_triangles(pont: &[[Vec3; 3]], coque: &[[Vec3; 3]]) -> Option<Self> {
        let horizontaux: Vec<&[Vec3; 3]> = pont
            .iter()
            .filter(|t| {
                let n = (t[1] - t[0]).cross(t[2] - t[0]);
                n.length_squared() > 1e-10 && n.normalize().y.abs() > 0.7
            })
            .collect();
        if horizontaux.is_empty() {
            return None;
        }
        let (a, b) = horizontaux
            .iter()
            .flat_map(|t| t.iter())
            .fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(a, b), p| {
                (a.min(p.xz()), b.max(p.xz()))
            });
        let nx = (((b.x - a.x) / PAS_M).ceil() as usize).max(1);
        let nz = (((b.y - a.y) / PAS_M).ceil() as usize).max(1);
        if nx * nz > 40_000 {
            return None;
        }
        let mut g = Self {
            origine: a,
            nx,
            nz,
            pont: vec![None; nx * nz],
            pavois: vec![f32::MIN; nx],
            bord: vec![None; nx * nz],
            largeur: vec![(f32::NAN, f32::NAN); nx],
        };
        // Bords exacts : arêtes des triangles du pont qui coupent le plan x de chaque station.
        for (i, l) in g.largeur.iter_mut().enumerate() {
            let x = a.x + (i as f32 + 0.5) * PAS_M;
            for t in &horizontaux {
                for (p, q) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    if (p.x - x) * (q.x - x) > 0.0 || (q.x - p.x).abs() < 1e-6 {
                        continue;
                    }
                    let z = p.z + (q.z - p.z) * (x - p.x) / (q.x - p.x);
                    *l = (l.0.min(z), l.1.max(z));
                }
            }
        }
        for k in 0..nz {
            for i in 0..nx {
                let c = g.centre(i, k);
                let mut haut: Option<f32> = None;
                for t in &horizontaux {
                    if let Some(y) = hauteur_dans(t, c) {
                        haut = Some(haut.map_or(y, |h: f32| h.max(y)));
                    }
                }
                g.pont[i + k * nx] = haut;
            }
        }
        // Pavois : le plus haut point de la coque à chaque station (au moins le pont + 30 cm).
        for t in coque {
            for p in t {
                let i = ((p.x - a.x) / PAS_M).floor();
                if i >= -1.0 && i <= nx as f32 {
                    let i = (i.max(0.0) as usize).min(nx - 1);
                    g.pavois[i] = g.pavois[i].max(p.y);
                }
            }
        }
        // Stations sans sommet de coque (maillage peu détaillé) : interpolées entre les stations connues.
        let connues: Vec<usize> = (0..nx).filter(|i| g.pavois[*i] > f32::MIN).collect();
        if let (Some(&premiere), Some(&derniere)) = (connues.first(), connues.last()) {
            for i in 0..nx {
                if g.pavois[i] > f32::MIN {
                    continue;
                }
                let avant = connues
                    .iter()
                    .rev()
                    .find(|&&j| j < i)
                    .copied()
                    .unwrap_or(premiere);
                let apres = connues.iter().find(|&&j| j > i).copied().unwrap_or(derniere);
                let (ya, yb) = (g.pavois[avant], g.pavois[apres]);
                let s = if apres == avant {
                    0.0
                } else {
                    (i as f32 - avant as f32) / (apres as f32 - avant as f32)
                };
                g.pavois[i] = ya + (yb - ya) * s;
            }
        }
        for i in 0..nx {
            let pont_max = (0..nz)
                .filter_map(|k| g.pont[i + k * nx])
                .fold(f32::MIN, f32::max);
            if pont_max > f32::MIN {
                g.pavois[i] = g.pavois[i].max(pont_max + 0.3);
            }
        }
        // Bords : case du pont dont une voisine en z (vers le bordé) est hors du pont.
        for k in 0..nz {
            for i in 0..nx {
                if g.pont[i + k * nx].is_none() {
                    continue;
                }
                let dehors =
                    |kk: isize| kk < 0 || kk >= nz as isize || g.pont[i + kk as usize * nx].is_none();
                let z = g.centre(i, k).y;
                let cote = if z >= 0.0 { 1.0 } else { -1.0 };
                let k_ext = k as isize + if cote > 0.0 { 1 } else { -1 };
                if dehors(k_ext) {
                    g.bord[i + k * nx] = Some((cote, z + cote * PAS_M * 0.5));
                }
            }
        }
        Some(g)
    }

    /// Nombre de cases du pont.
    pub fn cases(&self) -> usize {
        self.pont.iter().filter(|p| p.is_some()).count()
    }
}

/// Débit par mètre de crête (m²/s, positif vers le pont) d'un déversoir entre la mer et le pont : `dehors` et
/// `dedans`, hauteurs de l'eau au-dessus de la crête de chaque côté (négatives : sous la crête).
pub fn deversoir(dehors: f32, dedans: f32) -> f32 {
    let (amont, aval, sens) = if dehors >= dedans {
        (dehors, dedans, 1.0)
    } else {
        (dedans, dehors, -1.0)
    };
    if amont <= 0.0 || amont.is_nan() {
        return 0.0;
    }
    let libre = C_DEVERSOIR * amont * (2.0 * G * amont).sqrt();
    // Noyé : l'aval au-dessus de la crête freine le débit, jusqu'à zéro à niveaux égaux.
    let noye = if aval > 0.0 {
        bevy::math::ops::powf((1.0 - bevy::math::ops::powf(aval / amont, 1.5)).max(0.0), 0.385)
    } else {
        1.0
    };
    sens * libre * noye
}

/// Hauteur du triangle à la verticale de `p` (x, z), si `p` est dedans.
fn hauteur_dans(t: &[Vec3; 3], p: Vec2) -> Option<f32> {
    let (a, b, c) = (t[0].xz(), t[1].xz(), t[2].xz());
    let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
    if d.abs() < 1e-10 {
        return None;
    }
    let l1 = ((b.y - c.y) * (p.x - c.x) + (c.x - b.x) * (p.y - c.y)) / d;
    let l2 = ((c.y - a.y) * (p.x - c.x) + (a.x - c.x) * (p.y - c.y)) / d;
    let l3 = 1.0 - l1 - l2;
    (l1 >= -1e-4 && l2 >= -1e-4 && l3 >= -1e-4).then(|| l1 * t[0].y + l2 * t[1].y + l3 * t[2].y)
}

/// Maillages du pont d'un navire (posé par la construction automatique) : le rendu y dessine l'eau embarquée dans
/// le matériau du pont lui-même (bois mouillé, film d'eau qui court), sans couche par-dessus.
#[derive(Component, Debug, Clone)]
pub struct PiecesPont(pub Vec<Entity>);

/// Eau embarquée d'un navire.
#[derive(Component, Debug, Clone)]
pub struct EauPont {
    /// Grille du pont.
    pub grille: std::sync::Arc<GrillePont>,
    /// Hauteur d'eau par case (m).
    pub h: Vec<f32>,
    /// Flux sortants par case vers +x, −x, +z, −z (m³/s).
    flux: Vec<[f32; 4]>,
    /// Débit entré par-dessus le pavois récemment, par case (m³/s, lissé) : écume.
    pub entree: Vec<f32>,
    /// Débit par-dessus le pavois pendant le dernier [`EauPont::avancer`], par case du bord (m³/s, positif vers le
    /// pont, négatif vers la mer) : lame qui passe le pavois, gerbe.
    pub deverse: Vec<f32>,
    /// Débit sorti par les dalots pendant le dernier [`EauPont::avancer`], par case du bord (m³/s) : filets.
    pub vidange: Vec<f32>,
    /// Hauteur de la mer au-dessus du pont à la case du bord lors du dernier [`EauPont::avancer`] (m, négative si la
    /// mer est plus bas ; `NaN` hors du bord ou mer inconnue) : hauteur de chute des filets.
    pub mer_pont: Vec<f32>,
}

impl EauPont {
    /// Pont sec.
    pub fn nouvelle(grille: std::sync::Arc<GrillePont>) -> Self {
        let n = grille.nx * grille.nz;
        Self {
            grille,
            h: vec![0.0; n],
            flux: vec![[0.0; 4]; n],
            entree: vec![0.0; n],
            deverse: vec![0.0; n],
            vidange: vec![0.0; n],
            mer_pont: vec![f32::NAN; n],
        }
    }

    /// Poids de l'eau regroupé par blocs de [`ECHANTILLON_BORD`] × [`ECHANTILLON_BORD`] cases (1 m²) : (point au
    /// centre de gravité de l'eau du bloc, masse en kg), repère du navire. Pour [`crate::Navire::charges`].
    pub fn charges(&self) -> Vec<(Vec3, f32)> {
        let g = &self.grille;
        let b = ECHANTILLON_BORD;
        let mut blocs: std::collections::HashMap<(usize, usize), (Vec3, f32)> =
            std::collections::HashMap::new();
        for (c, &h) in self.h.iter().enumerate() {
            let (Some(y), true) = (g.pont[c], h > 1e-4) else {
                continue;
            };
            let (i, k) = (c % g.nx, c / g.nx);
            let p = g.centre(i, k);
            let kg = h * PAS_M * PAS_M * RHO_EAU;
            let e = blocs.entry((i / b, k / b)).or_insert((Vec3::ZERO, 0.0));
            e.0 += Vec3::new(p.x, y + h * 0.5, p.y) * kg;
            e.1 += kg;
        }
        blocs
            .into_values()
            .filter(|(_, kg)| *kg > 0.0)
            .map(|(m, kg)| (m / kg, kg))
            .collect()
    }

    /// Volume d'eau sur le pont (m³).
    pub fn volume(&self) -> f32 {
        self.h.iter().sum::<f32>() * PAS_M * PAS_M
    }

    /// Courant dans la case (m/s, repère du navire : x, z), pour les rides et l'écume du rendu.
    pub fn courant(&self, c: usize) -> Vec2 {
        let f = self.flux[c];
        Vec2::new(f[0] - f[1], f[2] - f[3]) / (PAS_M * self.h[c].max(0.02))
    }

    /// Vitesse de l'eau dans la case (m/s), pour l'écume.
    pub fn vitesse(&self, c: usize) -> f32 {
        let f = self.flux[c];
        let q = (f[0] - f[1]).abs() + (f[2] - f[3]).abs();
        q / (PAS_M * self.h[c].max(0.02))
    }

    /// Avance de `dt` s. `haut` : la verticale (vers le haut) dans le repère du navire. `mer(x, z, y)` : hauteur de
    /// la mer au-dessus du point du bordé `(x, y, z)` (repère du navire), en mètres, négative si la mer est plus
    /// bas ; `NaN` : pas d'échange avec la mer.
    ///
    /// La mer est lue **une fois par appel** et une fois par mètre de bord ([`ECHANTILLON_BORD`] cases) : la hauteur
    /// exacte de la mer (houle, FFT) coûte cher sur le CPU, et les sous-pas réutilisent ces valeurs.
    pub fn avancer(&mut self, haut: Vec3, dt: f32, mer: impl Fn(f32, f32, f32) -> f32) {
        let haut = haut.normalize_or(Vec3::Y);
        let h_dt = dt / SOUS_PAS as f32;
        let echantillons = self.lire_mer(&mer);
        self.deverse.fill(0.0);
        self.vidange.fill(0.0);
        for (m, (_, au_pont)) in self.mer_pont.iter_mut().zip(&echantillons) {
            *m = *au_pont;
        }
        for _ in 0..SOUS_PAS {
            self.pas(haut, h_dt, &echantillons);
        }
    }

    /// Mer au-dessus du pavois et au-dessus du pont pour chaque case du bord (`NaN` ailleurs), lue une fois par
    /// groupe de [`ECHANTILLON_BORD`] stations et par bord.
    fn lire_mer(&self, mer: &impl Fn(f32, f32, f32) -> f32) -> Vec<(f32, f32)> {
        let g = &self.grille;
        let nx = g.nx;
        let mut lues: std::collections::HashMap<(usize, bool), f32> = std::collections::HashMap::new();
        let mut valeurs = vec![(f32::NAN, f32::NAN); g.pont.len()];
        for (c, v) in valeurs.iter_mut().enumerate() {
            let (Some(y_pont), Some((cote, z_bord))) = (g.pont[c], g.bord[c]) else {
                continue;
            };
            let i = c % nx;
            // Une lecture au pavois par groupe ; au ras du pont, même point de bordé : la mer y est plus haute de
            // l'écart pavois − pont (NaN reste NaN : pas d'échange).
            let au_pavois = *lues
                .entry((i / ECHANTILLON_BORD, cote > 0.0))
                .or_insert_with(|| mer(g.centre(i, c / nx).x, z_bord, g.pavois[i]));
            *v = (au_pavois, au_pavois + (g.pavois[i] - y_pont));
        }
        valeurs
    }

    fn pas(&mut self, haut: Vec3, dt: f32, mer_bord: &[(f32, f32)]) {
        let g = self.grille.clone();
        let (nx, nz) = (g.nx, g.nz);
        let aire = PAS_M * PAS_M;
        // Hauteur de la surface de l'eau le long de la verticale.
        let surface = |c: usize, h: &[f32]| -> Option<f32> {
            let y = g.pont[c]?;
            let p = g.centre(c % nx, c / nx);
            Some(Vec3::new(p.x, y + h[c], p.y).dot(haut))
        };
        // 1. Flux entre cases voisines (tuyaux virtuels).
        for k in 0..nz {
            for i in 0..nx {
                let c = i + k * nx;
                let Some(s) = surface(c, &self.h) else {
                    continue;
                };
                let voisins = [
                    (i + 1 < nx).then(|| c + 1),
                    (i > 0).then(|| c - 1),
                    (k + 1 < nz).then(|| c + nx),
                    (k > 0).then(|| c - nx),
                ];
                for (d, v) in voisins.into_iter().enumerate() {
                    let f = &mut self.flux[c][d];
                    match v.and_then(|v| surface(v, &self.h)) {
                        Some(sv) => *f = (*f * AMORTI + dt * aire * G * (s - sv) / PAS_M).max(0.0),
                        None => *f = 0.0,
                    }
                }
                // On ne vide pas une case plus qu'elle ne contient.
                let total: f32 = self.flux[c].iter().sum::<f32>() * dt;
                let volume = self.h[c] * aire;
                if total > volume && total > 0.0 {
                    let r = volume / total;
                    for f in &mut self.flux[c] {
                        *f *= r;
                    }
                }
            }
        }
        // 2. Hauteurs : entrées des voisines moins sorties.
        let mut nouvelles = self.h.clone();
        for k in 0..nz {
            for i in 0..nx {
                let c = i + k * nx;
                if g.pont[c].is_none() {
                    continue;
                }
                let sortie: f32 = self.flux[c].iter().sum();
                let mut entree = 0.0;
                if i > 0 {
                    entree += self.flux[c - 1][0];
                }
                if i + 1 < nx {
                    entree += self.flux[c + 1][1];
                }
                if k > 0 {
                    entree += self.flux[c - nx][2];
                }
                if k + 1 < nz {
                    entree += self.flux[c + nx][3];
                }
                nouvelles[c] = (self.h[c] + dt * (entree - sortie) / aire).max(0.0);
            }
        }
        self.h = nouvelles;
        // 3. Échanges avec la mer sur les cases du bord : par-dessus le pavois, par les dalots.
        for (c, &(mer_pavois, mer_pont)) in mer_bord.iter().enumerate() {
            // Hors du bord (NaN), ou pas de mer connue (hors de l'eau, essais) : pas d'échange.
            if mer_pont.is_nan() {
                continue;
            }
            // Déversoir par-dessus le pavois, dans les deux sens : du plus haut (mer ou eau du pont) vers le plus
            // bas, noyé quand l'autre côté est aussi au-dessus de la crête (Villemonte). Les niveaux s'égalisent :
            // le pont ne se remplit jamais au-delà de la mer.
            let crete = g.pavois[c % g.nx];
            let dedans = g.pont[c].map_or(f32::MIN, |y| y + self.h[c]) - crete;
            let q_pavois = deversoir(mer_pavois, dedans) * PAS_M;
            // Dalots à clapet : l'eau du pont sort si elle est plus haute que la mer au ras du pont ; la mer
            // n'entre pas par là (elle n'entre que par-dessus le pavois).
            let charge = self.h[c] - mer_pont.max(0.0);
            let mut q_dalots = if charge > 0.0 {
                C_ORIFICE * DALOTS_M2_PAR_M * PAS_M * (2.0 * G * charge).sqrt()
            } else {
                0.0
            };
            let avant = self.h[c];
            // Les dalots ne vident pas plus que la case ne contient.
            q_dalots = q_dalots.min((avant * aire / dt + q_pavois).max(0.0));
            self.h[c] = (self.h[c] + dt * (q_pavois - q_dalots) / aire).max(0.0);
            self.deverse[c] += q_pavois / SOUS_PAS as f32;
            self.vidange[c] += q_dalots / SOUS_PAS as f32;
            let gagne = (self.h[c] - avant).max(0.0) * aire / dt;
            self.entree[c] = self.entree[c] * 0.97 + gagne * 0.03;
        }
        for (e, h) in self.entree.iter_mut().zip(&self.h) {
            if *h <= 0.0 {
                *e = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    /// Pont plat de 10 × 3 m à y = 2, pavois à 3 m.
    fn pont() -> Arc<GrillePont> {
        let c = |x: f32, z: f32, y: f32| Vec3::new(x, y, z);
        let pont = vec![
            [c(-5.0, -1.5, 2.0), c(5.0, -1.5, 2.0), c(5.0, 1.5, 2.0)],
            [c(-5.0, -1.5, 2.0), c(5.0, 1.5, 2.0), c(-5.0, 1.5, 2.0)],
        ];
        let coque = vec![[c(-5.0, -1.5, 3.0), c(5.0, -1.5, 3.0), c(5.0, 1.5, 3.0)]];
        Arc::new(GrillePont::depuis_triangles(&pont, &coque).expect("grille"))
    }

    /// Mer loin sous le pont.
    fn mer_basse(_: f32, _: f32, y: f32) -> f32 {
        -1.0 - y
    }

    #[test]
    fn la_grille_couvre_le_pont_et_trouve_ses_bords() {
        let g = pont();
        assert_eq!(g.cases(), 40 * 12);
        assert!(g.pavois.iter().all(|p| (*p - 3.0).abs() < 1e-4));
        let bords = g.bord.iter().filter(|b| b.is_some()).count();
        assert_eq!(bords, 2 * 40, "une rangée de chaque bord");
        assert!(
            g.largeur
                .iter()
                .all(|(a, b)| (*a + 1.5).abs() < 1e-4 && (*b - 1.5).abs() < 1e-4),
            "bords exacts du pont : {:?}",
            g.largeur.first()
        );
    }

    #[test]
    fn sans_mer_le_volume_se_conserve_et_coule_vers_le_bas() {
        let g = pont();
        let mut e = EauPont::nouvelle(g.clone());
        // Une flaque au milieu.
        let milieu = 20 + 6 * g.nx;
        e.h[milieu] = 0.5;
        let v0 = e.volume();
        // Gîte sur tribord (+Z bas) : la verticale du navire penche vers −Z.
        let haut = Vec3::new(0.0, 1.0, -0.3).normalize();
        for _ in 0..240 {
            e.avancer(haut, 1.0 / 60.0, |_, _, _| f32::NAN);
        }
        // Sans échange avec la mer, le volume reste (à 1 % près).
        let v1 = e.volume();
        assert!((v1 - v0).abs() < 0.01 * v0, "{v0} → {v1}");
        // L'eau est partie vers tribord (+Z).
        let (mut bas, mut haut_) = (0.0, 0.0);
        for k in 0..g.nz {
            for i in 0..g.nx {
                let h = e.h[i + k * g.nx];
                if g.centre(i, k).y > 0.0 {
                    bas += h;
                } else {
                    haut_ += h;
                }
            }
        }
        assert!(bas > 3.0 * haut_, "tribord {bas}, bâbord {haut_}");
    }

    /// Mesure (lancer avec `--ignored --nocapture`, en release) : coût d'un pas fixe sur un pont de 14 × 4 m mouillé.
    #[test]
    #[ignore = "mesure"]
    fn mesure_cout_d_un_pas() {
        let c = |x: f32, z: f32, y: f32| Vec3::new(x, y, z);
        let pont = vec![
            [c(-7.0, -2.0, 2.0), c(7.0, -2.0, 2.0), c(7.0, 2.0, 2.0)],
            [c(-7.0, -2.0, 2.0), c(7.0, 2.0, 2.0), c(-7.0, 2.0, 2.0)],
        ];
        let coque = vec![[c(-7.0, -2.0, 3.0), c(7.0, -2.0, 3.0), c(7.0, 2.0, 3.0)]];
        let g = Arc::new(GrillePont::depuis_triangles(&pont, &coque).expect("grille"));
        let mut e = EauPont::nouvelle(g);
        e.h.fill(0.08);
        let haut = Vec3::new(0.1, 1.0, -0.3).normalize();
        let n = 2000;
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            e.avancer(haut, 1.0 / 64.0, |_, _, y| 2.5 - y);
            let _ = e.charges();
        }
        let us = t0.elapsed().as_secs_f64() * 1e6 / f64::from(n);
        println!("pas fixe de l'eau du pont : {us:.1} µs");
    }

    #[test]
    fn les_charges_pesent_l_eau_du_pont_a_son_centre() {
        let g = pont();
        let mut e = EauPont::nouvelle(g.clone());
        // 10 cm d'eau sur la moitié tribord (z > 0).
        for k in 0..g.nz {
            for i in 0..g.nx {
                if g.centre(i, k).y > 0.0 {
                    e.h[i + k * g.nx] = 0.1;
                }
            }
        }
        let charges = e.charges();
        let total: f32 = charges.iter().map(|(_, kg)| kg).sum();
        assert!((total - e.volume() * RHO_EAU).abs() < 1.0, "{total}");
        let z_moyen = charges.iter().map(|(p, kg)| p.z * kg).sum::<f32>() / total;
        assert!(z_moyen > 0.5, "le poids est à tribord : {z_moyen}");
    }

    #[test]
    fn une_vague_au_dessus_du_pavois_embarque_de_l_eau() {
        let g = pont();
        let mut e = EauPont::nouvelle(g);
        // Mer 40 cm au-dessus du pavois (y = 3) pendant une demi-seconde.
        for _ in 0..30 {
            e.avancer(Vec3::Y, 1.0 / 60.0, |_, _, y| 3.4 - y);
        }
        assert!(e.volume() > 0.5, "{}", e.volume());
    }

    #[test]
    fn le_pont_ne_se_remplit_jamais_au_dela_de_la_mer() {
        let g = pont();
        let mut e = EauPont::nouvelle(g);
        // Mer 40 cm au-dessus du pavois (y = 3) pendant 60 s : le pont se remplit jusqu'au niveau de la mer, pas
        // au-delà (pont à y = 2 : au plus 1,4 m d'eau).
        for _ in 0..(60 * 60) {
            e.avancer(Vec3::Y, 1.0 / 60.0, |_, _, y| 3.4 - y);
        }
        let h_max = e.h.iter().copied().fold(0.0, f32::max);
        assert!(h_max < 1.45, "{h_max}");
        assert!(h_max > 1.2, "il s'est bien rempli : {h_max}");
    }

    #[test]
    fn le_deversoir_coule_du_plus_haut_vers_le_plus_bas() {
        assert!(deversoir(0.3, -1.0) > 0.0);
        assert!(deversoir(-1.0, 0.3) < 0.0);
        assert_eq!(deversoir(0.3, 0.3), 0.0);
        assert_eq!(deversoir(-0.1, -0.2), 0.0);
        assert!(deversoir(0.3, 0.29).abs() < deversoir(0.3, 0.0).abs());
    }

    #[test]
    fn la_mer_redescendue_le_pont_se_vide_par_les_dalots() {
        let g = pont();
        let mut e = EauPont::nouvelle(g);
        e.h.fill(0.1);
        let v0 = e.volume();
        for _ in 0..(60 * 20) {
            e.avancer(Vec3::Y, 1.0 / 60.0, mer_basse);
        }
        assert!(e.volume() < 0.1 * v0, "{v0} → {}", e.volume());
        assert!(e.h.iter().all(|h| *h >= 0.0));
    }

    #[test]
    fn le_debit_des_dalots_compte_l_eau_sortie() {
        let g = pont();
        let mut e = EauPont::nouvelle(g);
        e.h.fill(0.1);
        let v0 = e.volume();
        let dt = 1.0 / 60.0;
        let mut sorti = 0.0;
        for _ in 0..(60 * 5) {
            e.avancer(Vec3::Y, dt, mer_basse);
            sorti += e.vidange.iter().sum::<f32>() * dt;
            assert!(e.deverse.iter().all(|q| *q == 0.0), "la mer est sous le pavois");
        }
        let perdu = v0 - e.volume();
        assert!((sorti - perdu).abs() < 0.01 * v0, "sorti {sorti}, perdu {perdu}");
    }
}

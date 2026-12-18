//! Couche de densité peinte d'un biome (onglet « Nature » de l'éditeur, consigne N1).
//!
//! Le pinceau de l'éditeur écrit une **image de densité** par biome : un octet par texel de [`TEXEL_M`] m
//! (0 = rien, 255 = densité pleine du biome). Les texels sont rangés par tuiles de la taille d'une cellule de calcul
//! ([`TEXELS_COTE`] × [`TEXELS_COTE`] texels) ; seules les tuiles peintes existent. Une carte non peinte ne coûte
//! rien.
//!
//! Lecture au point : interpolation bilinéaire **entière** entre les centres des texels (positions en centimètres).
//! Le résultat est le même sur toute machine : le générateur reste déterministe.
//!
//! Donnée **non fiable** (fichier de carte) : nombre de tuiles borné ([`MAX_TUILES`]), tuiles dans les bornes du
//! monde, tuiles vides refusées à la lecture.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::geometrie::{Boite, Polygone, verifier_point};
use crate::zone::Cellule;
use crate::{CM_PAR_CELLULE, ErreurVegetation, TAILLE_CELLULE_M};

/// Côté d'un texel, en mètres.
pub const TEXEL_M: f32 = 4.0;
/// Marge de la gomme au-delà de son rayon (m) : une diagonale de texel, portée la plus grande de la lecture
/// bilinéaire ([`CoucheDensite::facteur_cm`] lit les 4 texels autour du point).
pub const MARGE_GOMME_M: f32 = TEXEL_M * std::f32::consts::SQRT_2;
/// Côté d'un texel, en centimètres.
pub const CM_TEXEL: i32 = 400;
/// Texels par côté de tuile (une tuile = une cellule de calcul).
pub const TEXELS_COTE: usize = (CM_PAR_CELLULE / CM_TEXEL) as usize;
/// Texels par tuile.
pub const TEXELS_TUILE: usize = TEXELS_COTE * TEXELS_COTE;
/// Nombre maximal de tuiles dans une couche (toute la carte de 32 × 32 km : 250 000 tuiles).
pub const MAX_TUILES: usize = 262_144;
/// Indice de cellule maximal (± 100 km).
const MAX_INDICE_CELLULE: i32 = (crate::BORNE_COORDONNEE_M / TAILLE_CELLULE_M) as i32;
/// Dénominateur de la valeur bilinéaire : 255 × 400 × 400.
const PLEIN: u32 = 255 * (CM_TEXEL as u32) * (CM_TEXEL as u32);

/// Texels d'une tuile, ligne par ligne (Z puis X).
pub type Tuile = [u8; TEXELS_TUILE];

/// Ancien contenu des tuiles touchées par un geste : rendu à [`CoucheDensite::restaurer`] pour l'annuler.
pub type Avant = Vec<(Cellule, Option<Arc<Tuile>>)>;

/// Image de densité d'un biome. Les tuiles sont partagées (`Arc`) : copier la couche pour l'historique coûte peu.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CoucheDensite {
    tuiles: BTreeMap<Cellule, Arc<Tuile>>,
}

/// Indice global d'un texel → (tuile, rang dans la tuile).
fn tuile_de(ix: i32, iz: i32) -> (Cellule, usize) {
    let n = TEXELS_COTE as i32;
    let c = Cellule {
        x: ix.div_euclid(n),
        z: iz.div_euclid(n),
    };
    let r = (iz.rem_euclid(n) * n + ix.rem_euclid(n)) as usize;
    (c, r)
}

/// Centre d'un texel, en mètres.
fn centre_texel(ix: i32, iz: i32) -> [f32; 2] {
    [(ix as f32 + 0.5) * TEXEL_M, (iz as f32 + 0.5) * TEXEL_M]
}

/// Texels dont le centre est dans la boîte.
fn texels_de(b: Boite) -> impl Iterator<Item = (i32, i32)> {
    let ix0 = (b.min[0] / TEXEL_M - 0.5).ceil() as i32;
    let iz0 = (b.min[1] / TEXEL_M - 0.5).ceil() as i32;
    let ix1 = (b.max[0] / TEXEL_M - 0.5).floor() as i32;
    let iz1 = (b.max[1] / TEXEL_M - 0.5).floor() as i32;
    (iz0..=iz1).flat_map(move |iz| (ix0..=ix1).map(move |ix| (ix, iz)))
}

fn cellule_dans_le_monde(c: Cellule) -> bool {
    c.x.abs() <= MAX_INDICE_CELLULE && c.z.abs() <= MAX_INDICE_CELLULE
}

impl CoucheDensite {
    /// Valide et construit une couche à partir de ses tuiles (lecture d'une carte).
    pub fn depuis_tuiles(
        tuiles: impl IntoIterator<Item = (Cellule, Tuile)>,
    ) -> Result<Self, ErreurVegetation> {
        let mut couche = Self::default();
        for (c, t) in tuiles {
            if couche.tuiles.len() >= MAX_TUILES {
                return Err(ErreurVegetation::TropDeTuiles);
            }
            if !cellule_dans_le_monde(c) {
                return Err(ErreurVegetation::CoordonneeInvalide);
            }
            if t.iter().all(|&v| v == 0) {
                return Err(ErreurVegetation::TuileVide { x: c.x, z: c.z });
            }
            if couche.tuiles.insert(c, Arc::new(t)).is_some() {
                return Err(ErreurVegetation::TuileEnDouble { x: c.x, z: c.z });
            }
        }
        Ok(couche)
    }

    /// Tuiles peintes, rangées par cellule (ordre stable : sert à l'écriture du fichier).
    pub fn tuiles(&self) -> impl Iterator<Item = (Cellule, &Tuile)> {
        self.tuiles.iter().map(|(c, t)| (*c, &**t))
    }

    /// Nombre de tuiles peintes.
    pub fn len(&self) -> usize {
        self.tuiles.len()
    }

    /// Rien de peint ?
    pub fn is_empty(&self) -> bool {
        self.tuiles.is_empty()
    }

    /// Tuile de la cellule, si elle est peinte.
    pub fn tuile(&self, c: Cellule) -> Option<&Tuile> {
        self.tuiles.get(&c).map(|t| &**t)
    }

    /// Une plante peut-elle pousser dans la cellule ? Vrai si la cellule ou une voisine est peinte (l'interpolation
    /// déborde d'un demi-texel sur les cellules voisines).
    pub fn touche(&self, c: Cellule) -> bool {
        (-1..=1).any(|dz| (-1..=1).any(|dx| self.tuiles.contains_key(&c.decalee(dx, dz))))
    }

    /// Cellules où une plante peut pousser (peintes et voisines), sans doublon, dans l'ordre des cellules.
    pub fn cellules(&self) -> Vec<Cellule> {
        let mut v: Vec<Cellule> = self
            .tuiles
            .keys()
            .flat_map(|c| (-1..=1).flat_map(move |dz| (-1..=1).map(move |dx| c.decalee(dx, dz))))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Boîte englobante des tuiles peintes (`None` si rien n'est peint).
    pub fn boite(&self) -> Option<Boite> {
        let mut it = self.tuiles.keys();
        let premiere = it.next()?.boite();
        Some(it.fold(premiere, |b, c| {
            let cb = c.boite();
            Boite {
                min: [b.min[0].min(cb.min[0]), b.min[1].min(cb.min[1])],
                max: [b.max[0].max(cb.max[0]), b.max[1].max(cb.max[1])],
            }
        }))
    }

    /// Valeur d'un texel (0 hors des tuiles peintes).
    pub fn texel(&self, ix: i32, iz: i32) -> u8 {
        let (c, r) = tuile_de(ix, iz);
        self.tuiles.get(&c).map_or(0, |t| t[r])
    }

    /// Densité au point (en centimètres), dans [0, 1]. Interpolation bilinéaire entière : exacte sur toute machine.
    pub fn facteur_cm(&self, x_cm: i32, z_cm: i32) -> f32 {
        let gx = x_cm - CM_TEXEL / 2;
        let gz = z_cm - CM_TEXEL / 2;
        let (ix, iz) = (gx.div_euclid(CM_TEXEL), gz.div_euclid(CM_TEXEL));
        let fx = gx.rem_euclid(CM_TEXEL) as u32;
        let fz = gz.rem_euclid(CM_TEXEL) as u32;
        let n = CM_TEXEL as u32;
        let v = |dx: i32, dz: i32| u32::from(self.texel(ix + dx, iz + dz));
        let bas = v(0, 0) * (n - fx) + v(1, 0) * fx;
        let haut = v(0, 1) * (n - fx) + v(1, 1) * fx;
        let somme = bas * (n - fz) + haut * fz;
        somme as f32 / PLEIN as f32
    }

    /// Densité au point (en mètres), arrondi au centimètre.
    pub fn facteur_m(&self, x: f32, z: f32) -> f32 {
        self.facteur_cm((x * 100.0).round() as i32, (z * 100.0).round() as i32)
    }

    /// Change des texels par une fonction (ancienne valeur, centre du texel) → nouvelle valeur. Les tuiles qui
    /// deviennent vides disparaissent. Renvoie l'ancien contenu des tuiles touchées (annulation).
    fn modifier(
        &mut self,
        boite: Boite,
        mut f: impl FnMut(u8, [f32; 2]) -> u8,
    ) -> Result<Avant, ErreurVegetation> {
        verifier_point(boite.min)?;
        verifier_point(boite.max)?;
        let mut avant: BTreeMap<Cellule, Option<Arc<Tuile>>> = BTreeMap::new();
        for (ix, iz) in texels_de(boite) {
            let (c, r) = tuile_de(ix, iz);
            let ancienne = self.tuiles.get(&c).map_or(0, |t| t[r]);
            let nouvelle = f(ancienne, centre_texel(ix, iz));
            if nouvelle == ancienne {
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(e) = avant.entry(c) {
                if !self.tuiles.contains_key(&c) && self.tuiles.len() >= MAX_TUILES {
                    return Err(ErreurVegetation::TropDeTuiles);
                }
                e.insert(self.tuiles.get(&c).cloned());
            }
            let t = self
                .tuiles
                .entry(c)
                .or_insert_with(|| Arc::new([0; TEXELS_TUILE]));
            Arc::make_mut(t)[r] = nouvelle;
        }
        for c in avant.keys() {
            if self.tuiles.get(c).is_some_and(|t| t.iter().all(|&v| v == 0)) {
                self.tuiles.remove(c);
            }
        }
        Ok(avant.into_iter().collect())
    }

    /// Coup de pinceau : rapproche la densité de 255 (ou de 0 avec la gomme). `force` (0 à 1) règle l'écart comblé
    /// au centre ; l'effet s'estompe jusqu'au bord du cercle. Renvoie l'ancien contenu des tuiles touchées.
    ///
    /// Gomme (décision de Boss, E6) : bord net, sans fondu. Tous les texels dont le centre est à moins de
    /// `rayon_m` + [`MARGE_GOMME_M`] reçoivent la même force : à force 1, aucune lecture bilinéaire
    /// ([`Self::facteur_cm`]) dans le disque de rayon `rayon_m` ne trouve de densité, donc aucune plante n'y revient.
    pub fn peindre(
        &mut self,
        centre: [f32; 2],
        rayon_m: f32,
        force: f32,
        gomme: bool,
    ) -> Result<Avant, ErreurVegetation> {
        verifier_point(centre)?;
        if !(rayon_m.is_finite() && (1.0..=500.0).contains(&rayon_m)) {
            return Err(ErreurVegetation::Parametre {
                champ: "rayon_m",
                valeur: rayon_m,
            });
        }
        if !(force.is_finite() && (0.0..=1.0).contains(&force)) {
            return Err(ErreurVegetation::Parametre {
                champ: "force",
                valeur: force,
            });
        }
        let boite = Boite {
            min: [centre[0] - rayon_m, centre[1] - rayon_m],
            max: [centre[0] + rayon_m, centre[1] + rayon_m],
        };
        let cible = if gomme { 0.0 } else { 255.0 };
        let (rayon_m, boite) = if gomme {
            let r = rayon_m + MARGE_GOMME_M;
            let boite = Boite {
                min: [centre[0] - r, centre[1] - r],
                max: [centre[0] + r, centre[1] + r],
            };
            (r, boite)
        } else {
            (rayon_m, boite)
        };
        self.modifier(boite, |v, p| {
            let dx = p[0] - centre[0];
            let dz = p[1] - centre[1];
            let d = (dx * dx + dz * dz).sqrt() / rayon_m;
            if d >= 1.0 {
                return v;
            }
            // Gomme : bord net. Pinceau : plein sur la moitié intérieure, fondu doux ensuite.
            let s = if gomme {
                0.0
            } else {
                ((d - 0.5) / 0.5).clamp(0.0, 1.0)
            };
            let w = 1.0 - s * s * (3.0 - 2.0 * s);
            let v = f32::from(v);
            let n = v + (cible - v) * force * w;
            // Toujours au moins un cran vers la cible (sinon une force faible ne finit jamais).
            let n = if gomme { n.floor() } else { n.ceil() };
            n.clamp(0.0, 255.0) as u8
        })
    }

    /// Remplit un polygone (outil zone) à la valeur donnée : la densité monte jusqu'à `valeur`, jamais ne baisse.
    /// Renvoie l'ancien contenu des tuiles touchées.
    pub fn remplir(&mut self, polygone: &Polygone, valeur: u8) -> Result<Avant, ErreurVegetation> {
        self.modifier(polygone.boite(), |v, p| {
            if polygone.contient(p) { v.max(valeur) } else { v }
        })
    }

    /// Vide un polygone (gomme en zone). Renvoie l'ancien contenu des tuiles touchées.
    pub fn vider(&mut self, polygone: &Polygone) -> Result<Avant, ErreurVegetation> {
        self.modifier(polygone.boite(), |v, p| if polygone.contient(p) { 0 } else { v })
    }

    /// Remet les tuiles d'avant un geste (annulation). Renvoie le contenu remplacé (pour refaire).
    pub fn restaurer(&mut self, avant: Avant) -> Avant {
        avant
            .into_iter()
            .map(|(c, t)| {
                let ancien = match t {
                    Some(t) => self.tuiles.insert(c, t),
                    None => self.tuiles.remove(&c),
                };
                (c, ancien)
            })
            .collect()
    }

    /// Surface peinte pondérée par la densité, en hectares.
    pub fn surface_ha(&self) -> f32 {
        let somme: u64 = self
            .tuiles
            .values()
            .map(|t| t.iter().map(|&v| u64::from(v)).sum::<u64>())
            .sum();
        somme as f32 / 255.0 * TEXEL_M * TEXEL_M / 10_000.0
    }
}

/// En-tête du fichier binaire d'une couche de densité.
pub const MAGIE: &[u8; 8] = b"MCFVDEN1";
/// Taille maximale du fichier d'une couche, en octets (64 Mio).
pub const MAX_OCTETS: usize = 64 * 1024 * 1024;

fn erreur_format<T>() -> Result<T, ErreurVegetation> {
    Err(ErreurVegetation::Format)
}

impl CoucheDensite {
    /// Encode la couche : en-tête, nombre de tuiles (u32), puis par tuile X et Z (i32), nombre de plages (u16) et
    /// plages (longueur − 1, valeur) en octets. Petit-boutiste. Une tuile peu peinte tient en quelques octets.
    pub fn encoder(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(12 + self.tuiles.len() * 24);
        o.extend_from_slice(MAGIE);
        o.extend_from_slice(&(self.tuiles.len() as u32).to_le_bytes());
        let mut plages: Vec<(u8, u8)> = Vec::with_capacity(TEXELS_TUILE);
        for (c, t) in &self.tuiles {
            o.extend_from_slice(&c.x.to_le_bytes());
            o.extend_from_slice(&c.z.to_le_bytes());
            plages.clear();
            for &v in t.iter() {
                match plages.last_mut() {
                    Some((n, w)) if *w == v && *n < 255 => *n += 1,
                    _ => plages.push((0, v)),
                }
            }
            o.extend_from_slice(&(plages.len() as u16).to_le_bytes());
            for (n, v) in &plages {
                o.push(*n);
                o.push(*v);
            }
        }
        o
    }

    /// Décode et valide une couche (donnée non fiable : taille, nombre de tuiles, plages qui couvrent exactement une
    /// tuile, tuiles non vides, sans doublon, dans le monde).
    pub fn decoder(octets: &[u8]) -> Result<Self, ErreurVegetation> {
        if octets.len() > MAX_OCTETS || octets.len() < 12 || &octets[..8] != MAGIE {
            return erreur_format();
        }
        let mut pos = 8;
        let mut lire = |n: usize| -> Result<&[u8], ErreurVegetation> {
            let fin = pos + n;
            if fin > octets.len() {
                return Err(ErreurVegetation::Format);
            }
            let s = &octets[pos..fin];
            pos = fin;
            Ok(s)
        };
        let u32_de = |s: &[u8]| u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
        let nombre = u32_de(lire(4)?) as usize;
        if nombre > MAX_TUILES {
            return Err(ErreurVegetation::TropDeTuiles);
        }
        let mut tuiles = Vec::with_capacity(nombre.min(4_096));
        for _ in 0..nombre {
            let x = u32_de(lire(4)?) as i32;
            let z = u32_de(lire(4)?) as i32;
            let n = lire(2)?;
            let n = usize::from(u16::from_le_bytes([n[0], n[1]]));
            if n == 0 || n > TEXELS_TUILE {
                return erreur_format();
            }
            let p = lire(2 * n)?;
            let mut t = [0u8; TEXELS_TUILE];
            let mut i = 0;
            for &[n, valeur] in p.as_chunks::<2>().0 {
                let long = usize::from(n) + 1;
                if i + long > TEXELS_TUILE {
                    return erreur_format();
                }
                t[i..i + long].fill(valeur);
                i += long;
            }
            if i != TEXELS_TUILE {
                return erreur_format();
            }
            tuiles.push((Cellule { x, z }, t));
        }
        if pos != octets.len() {
            return erreur_format();
        }
        Self::depuis_tuiles(tuiles)
    }
}

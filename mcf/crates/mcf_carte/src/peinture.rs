//! Peinture du sol : revêtements (bitume, gravier, dalles…) peints au pinceau sur le terrain. La peinture n'a pas de
//! géométrie propre : elle colore le terrain final, donc elle épouse le relief, les talus et les terrassements, et se
//! voit à toute distance (places, quais, parkings, chemins).
//!
//! Stockage : grille monde de [`RESOLUTION_M`] ancrée au coin nord-ouest de la carte, découpée en blocs de
//! [`COTE_BLOC`] texels (64 m). La grille est creuse : seuls les blocs peints existent. Chaque texel porte une
//! surface et une couverture (0 à 255) : une seule surface par texel, les fondus entre surfaces voisines et avec le
//! terrain se font au rendu (interpolation entre texels).
//!
//! Fichiers `peinture/p_X_Z.png` (niveaux de gris + alpha 8 bits : gris = code de surface, alpha = couverture),
//! non fiables : dimensions, format, codes et position du bloc vérifiés avant usage.

use std::collections::BTreeMap;
use std::io::Cursor;

use mcf_geo::P2;

use crate::manifeste::Manifeste;

/// Côté d'un texel de peinture (m).
pub const RESOLUTION_M: f64 = 0.5;
/// Texels par côté de bloc.
pub const COTE_BLOC: usize = 128;
/// Côté d'un bloc (m).
pub const COTE_BLOC_M: f64 = COTE_BLOC as f64 * RESOLUTION_M;
/// Blocs peints au plus (16 384 blocs de 64 m = 67 km², 512 Mio en mémoire au pire).
pub const MAX_BLOCS: usize = 16_384;
/// Rayon maximal du pinceau (m).
pub const RAYON_MAX_M: f64 = 200.0;
/// Rayon minimal du pinceau (m) : un texel.
pub const RAYON_MIN_M: f64 = 0.25;
/// Poids maximal d'un fichier de bloc (octets) ; un bloc brut fait 32 Kio.
pub const MAX_OCTETS_BLOC: u64 = 256 * 1024;

/// Revêtement peint. Les codes sont écrits dans les fichiers : ne jamais les changer ni les réutiliser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Surface {
    /// Bitume (parkings, cours, voies sans tracé).
    Bitume = 1,
    /// Gravier clair (allées, parkings de terre battue).
    Gravier = 2,
    /// Grandes dalles de pierre (places).
    Dalles = 3,
    /// Pavés (vieilles rues, places).
    Paves = 4,
    /// Béton en plaques (zones industrielles, trottoirs larges).
    Beton = 5,
    /// Terre battue (chemins, chantiers).
    Terre = 6,
    /// Sable (plages, terrains de jeu).
    Sable = 7,
    /// Pierre de quai (ports, digues).
    Quai = 8,
}

/// Nombre de surfaces (codes 1 à `NB_SURFACES`).
pub const NB_SURFACES: usize = 8;

impl Surface {
    /// Toutes les surfaces, dans l'ordre des codes.
    pub const TOUTES: [Surface; NB_SURFACES] = [
        Surface::Bitume,
        Surface::Gravier,
        Surface::Dalles,
        Surface::Paves,
        Surface::Beton,
        Surface::Terre,
        Surface::Sable,
        Surface::Quai,
    ];

    /// Code écrit dans les fichiers (1 à [`NB_SURFACES`] ; 0 = rien).
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Surface d'un code (`None` pour 0 ou un code inconnu).
    pub fn depuis_code(code: u8) -> Option<Self> {
        Self::TOUTES.into_iter().find(|s| s.code() == code)
    }

    /// Nom affiché.
    pub const fn nom(self) -> &'static str {
        match self {
            Self::Bitume => "Bitume",
            Self::Gravier => "Gravier",
            Self::Dalles => "Dalles",
            Self::Paves => "Pavés",
            Self::Beton => "Béton",
            Self::Terre => "Terre battue",
            Self::Sable => "Sable",
            Self::Quai => "Pierre de quai",
        }
    }

    /// Clé stable (pilotage, dossiers de textures).
    pub const fn cle(self) -> &'static str {
        match self {
            Self::Bitume => "bitume",
            Self::Gravier => "gravier",
            Self::Dalles => "dalles",
            Self::Paves => "paves",
            Self::Beton => "beton",
            Self::Terre => "terre",
            Self::Sable => "sable",
            Self::Quai => "quai",
        }
    }

    /// Surface d'une clé.
    pub fn depuis_cle(cle: &str) -> Option<Self> {
        Self::TOUTES.into_iter().find(|s| s.cle() == cle)
    }

    /// Couleur du Plan (sRGB).
    pub const fn couleur_plan(self) -> [u8; 3] {
        match self {
            Self::Bitume => [92, 94, 98],
            Self::Gravier => [205, 190, 160],
            Self::Dalles => [176, 172, 164],
            Self::Paves => [140, 136, 128],
            Self::Beton => [190, 188, 182],
            Self::Terre => [150, 116, 82],
            Self::Sable => [226, 208, 160],
            Self::Quai => [168, 154, 132],
        }
    }

    /// Adhérence relative d'un pneu sur ce revêtement **sec** (1 = bitume sec, la référence des fiches de véhicules,
    /// voir `mcf_vehicule::sol::Contact::adherence`). Ordres de grandeur des coefficients pneu / sol usuels (bitume
    /// sec 0,9 à 1 ; pavés 0,75 ; gravier 0,55 à 0,6 ; terre 0,6 à 0,7 ; sable meuble 0,4 à 0,5) : à affiner aux essais.
    pub const fn adherence(self) -> f32 {
        match self {
            Self::Bitume => 1.0,
            Self::Gravier => 0.6,
            Self::Dalles => 0.8,
            Self::Paves => 0.75,
            Self::Beton => 0.95,
            Self::Terre => 0.65,
            Self::Sable => 0.45,
            Self::Quai => 0.8,
        }
    }

    /// Adhérence relative sur ce revêtement **détrempé** (même référence que [`Surface::adherence`]). La pierre
    /// polie (dalles, pavés, quai) devient glissante, la terre tourne à la boue, le sable mouillé se tasse.
    pub const fn adherence_mouillee(self) -> f32 {
        match self {
            Self::Bitume => 0.7,
            Self::Gravier => 0.55,
            Self::Dalles => 0.5,
            Self::Paves => 0.5,
            Self::Beton => 0.7,
            Self::Terre => 0.4,
            Self::Sable => 0.55,
            Self::Quai => 0.5,
        }
    }

    /// Adhérence relative selon le mouillage (0 = sec, 1 = détrempé ; borné).
    pub fn adherence_a(self, mouillage: f32) -> f32 {
        let m = if mouillage.is_finite() {
            mouillage.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.adherence() + (self.adherence_mouillee() - self.adherence()) * m
    }

    /// Famille de sons de pas et de roulement (clé stable, choisie par le jeu dans sa banque de sons).
    pub const fn son(self) -> &'static str {
        match self {
            Self::Bitume | Self::Beton => "dur",
            Self::Dalles | Self::Paves | Self::Quai => "pierre",
            Self::Gravier => "gravier",
            Self::Terre => "terre",
            Self::Sable => "sable",
        }
    }
}

/// Un bloc de [`COTE_BLOC`]² texels `[code de surface, couverture]`, rangés par lignes (z puis x).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bloc {
    texels: Box<[[u8; 2]]>,
}

impl Bloc {
    fn vide() -> Self {
        Self {
            texels: vec![[0, 0]; COTE_BLOC * COTE_BLOC].into_boxed_slice(),
        }
    }

    /// Taille des texels en mémoire (octets).
    pub fn octets(&self) -> usize {
        self.texels.len() * size_of::<[u8; 2]>()
    }

    /// Texel `(x, z)` du bloc : `[code, couverture]`.
    pub fn texel(&self, x: usize, z: usize) -> [u8; 2] {
        self.texels[z * COTE_BLOC + x]
    }

    /// Texels, par lignes.
    pub fn texels(&self) -> &[[u8; 2]] {
        &self.texels
    }

    fn est_vide(&self) -> bool {
        self.texels.iter().all(|t| t[1] == 0)
    }
}

/// Peinture du sol de toute la carte (creuse).
#[derive(Debug, Clone, Default)]
pub struct Peinture {
    blocs: BTreeMap<(usize, usize), Bloc>,
    /// Version de la dernière modification de chaque bloc touché (retirés compris).
    versions: BTreeMap<(usize, usize), u64>,
    /// Dernière version attribuée.
    version: u64,
}

/// Blocs par côté de carte.
pub fn blocs_par_cote(m: &Manifeste) -> (usize, usize) {
    (
        (m.taille_m[0] / COTE_BLOC_M).ceil() as usize,
        (m.taille_m[1] / COTE_BLOC_M).ceil() as usize,
    )
}

/// Texel global (depuis le coin nord-ouest) qui contient `p`, peut être hors de la carte.
pub fn texel_de(m: &Manifeste, p: P2) -> (i64, i64) {
    let (coin, _) = m.bornes();
    (
        ((p[0] - coin[0]) / RESOLUTION_M).floor() as i64,
        ((p[1] - coin[1]) / RESOLUTION_M).floor() as i64,
    )
}

/// Position (m) du coin nord-ouest du texel global `t`.
pub fn position_texel(m: &Manifeste, t: (i64, i64)) -> P2 {
    let (coin, _) = m.bornes();
    [
        coin[0] + t.0 as f64 * RESOLUTION_M,
        coin[1] + t.1 as f64 * RESOLUTION_M,
    ]
}

fn lisse(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Tirage pseudo-aléatoire déterministe (0 à 1) d'un texel pour un coup de pinceau : `coup` change à chaque coup,
/// pour que les coups successifs gagnent d'autres texels.
fn tirage(tx: i64, tz: i64, coup: u64) -> f64 {
    let mut x = (tx as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((tz as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
        .wrapping_add(coup.wrapping_mul(0x1656_67B1_9E37_79F9));
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 11) as f64 / (1u64 << 53) as f64
}

/// Applique `surface` (`None` : gomme) avec le poids `w` (0 à 1) à un texel. Renvoie vrai s'il a changé.
///
/// Sur un **autre** revêtement, le texel (un seul code) bascule entier vers le nouveau avec la probabilité `w`
/// (`tirage` : son tirage pour ce coup) et garde au moins sa couverture : peindre du gravier sur des pavés ne fait
/// jamais réapparaître le terrain, un pinceau doux sème le nouveau revêtement texel par texel (le rendu fond ce semis
/// par hauteur) et les coups successifs s'accumulent.
fn appliquer(t: &mut [u8; 2], surface: Option<Surface>, w: f64, tirage: f64) -> bool {
    let avant = *t;
    let cov = f64::from(t[1]);
    *t = match surface {
        None => {
            let c = (cov * (1.0 - w)).floor();
            if c <= 0.0 { [0, 0] } else { [t[0], c as u8] }
        }
        Some(s) if t[0] == s.code() || t[1] == 0 => {
            [s.code(), (cov + (255.0 - cov) * w).ceil().min(255.0) as u8]
        }
        Some(s) if tirage < w => [s.code(), cov.max((255.0 * w).ceil()).min(255.0) as u8],
        Some(_) => *t,
    };
    *t != avant
}

/// Points au plus d'une zone peinte.
pub const MAX_POINTS_ZONE: usize = 4096;
/// Fondu maximal du bord d'une zone (m).
pub const FONDU_MAX_M: f64 = 20.0;

/// Vérifie une zone à peindre : 3 à [`MAX_POINTS_ZONE`] points dans la carte, bords qui ne se croisent pas.
pub fn valider_zone(m: &Manifeste, zone: &[P2]) -> Result<(), String> {
    if zone.len() < 3 || zone.len() > MAX_POINTS_ZONE {
        return Err(format!("zone : 3 à {MAX_POINTS_ZONE} points"));
    }
    if !zone.iter().all(|p| m.contient(*p)) {
        return Err("zone : un point est hors de la carte".into());
    }
    if !mcf_geo::polygone::est_simple(zone) {
        return Err("zone : ses bords se croisent".into());
    }
    Ok(())
}

impl Peinture {
    /// Blocs (dans la carte) que touche le rectangle englobant d'une zone.
    pub fn blocs_zone(m: &Manifeste, zone: &[P2]) -> Vec<(usize, usize)> {
        if zone.is_empty() {
            return Vec::new();
        }
        let (a, b) = mcf_geo::polygone::englobant(zone);
        let (coin, _) = m.bornes();
        let (nbx, nbz) = blocs_par_cote(m);
        let i =
            |v: f64, c: f64, n: usize| ((v - c) / COTE_BLOC_M).floor().clamp(0.0, n as f64 - 1.0) as usize;
        let (x0, x1) = (i(a[0], coin[0], nbx), i(b[0], coin[0], nbx));
        let (z0, z1) = (i(a[1], coin[1], nbz), i(b[1], coin[1], nbz));
        (z0..=z1).flat_map(|z| (x0..=x1).map(move |x| (x, z))).collect()
    }

    /// Remplit une zone (polygone simple, voir [`valider_zone`]) : pleine couverture à l'intérieur, fondu sur
    /// `fondu_m` mètres le long du bord intérieur. `surface` `None` : gomme. Renvoie `false` si des blocs neufs n'ont
    /// pas pu être créés (plafond [`MAX_BLOCS`]).
    pub fn remplir_zone(
        &mut self,
        m: &Manifeste,
        surface: Option<Surface>,
        zone: &[P2],
        fondu_m: f64,
    ) -> bool {
        if valider_zone(m, zone).is_err() {
            return true;
        }
        let fondu = fondu_m.clamp(0.0, FONDU_MAX_M);
        let coup = self.version;
        let mut anneau = zone.to_vec();
        anneau.push(zone[0]);
        let (coin, _) = m.bornes();
        let (a, b) = mcf_geo::polygone::englobant(zone);
        let (ta, tb) = (texel_de(m, a), texel_de(m, b));
        let mut complet = true;
        for k in Self::blocs_zone(m, zone) {
            let existe = self.blocs.contains_key(&k);
            if !existe && (surface.is_none() || self.blocs.len() >= MAX_BLOCS) {
                complet &= surface.is_none();
                continue;
            }
            let mut bloc = self.blocs.remove(&k).unwrap_or_else(Bloc::vide);
            let (ox, oz) = ((k.0 * COTE_BLOC) as i64, (k.1 * COTE_BLOC) as i64);
            let mut change = false;
            for tz in ta.1.max(oz)..=tb.1.min(oz + COTE_BLOC as i64 - 1) {
                for tx in ta.0.max(ox)..=tb.0.min(ox + COTE_BLOC as i64 - 1) {
                    let c = [
                        coin[0] + (tx as f64 + 0.5) * RESOLUTION_M,
                        coin[1] + (tz as f64 + 0.5) * RESOLUTION_M,
                    ];
                    if !mcf_geo::polygone::contient(zone, c) {
                        continue;
                    }
                    let w = if fondu > 0.0 {
                        lisse(0.0, fondu, mcf_geo::distance_polyligne(c, &anneau))
                    } else {
                        1.0
                    };
                    if w > 0.0 {
                        let t = &mut bloc.texels[(tz - oz) as usize * COTE_BLOC + (tx - ox) as usize];
                        change |= appliquer(t, surface, w, tirage(tx, tz, coup));
                    }
                }
            }
            if change {
                self.version += 1;
                self.versions.insert(k, self.version);
            }
            if !bloc.est_vide() {
                self.blocs.insert(k, bloc);
            }
        }
        complet
    }

    /// Bloc peint `(bx, bz)`.
    pub fn bloc(&self, k: (usize, usize)) -> Option<&Bloc> {
        self.blocs.get(&k)
    }

    /// Blocs peints.
    pub fn blocs(&self) -> impl Iterator<Item = (&(usize, usize), &Bloc)> {
        self.blocs.iter()
    }

    /// Nombre de blocs peints.
    pub fn nb_blocs(&self) -> usize {
        self.blocs.len()
    }

    /// Dernière version attribuée (croît à chaque modification).
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Blocs modifiés (ou retirés) après la version `v`.
    pub fn blocs_changes_depuis(&self, v: u64) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.versions
            .iter()
            .filter(move |(_, w)| **w > v)
            .map(|(k, _)| *k)
    }

    /// Remplace un bloc (`None` : le retire) et rend l'ancien. Un bloc vide est retiré.
    pub fn poser(&mut self, k: (usize, usize), b: Option<Bloc>) -> Option<Bloc> {
        self.version += 1;
        self.versions.insert(k, self.version);
        match b.filter(|b| !b.est_vide()) {
            Some(b) => self.blocs.insert(k, b),
            None => self.blocs.remove(&k),
        }
    }

    /// Blocs (dans la carte) que touche un disque.
    pub fn blocs_disque(m: &Manifeste, centre: P2, rayon: f64) -> Vec<(usize, usize)> {
        let (coin, _) = m.bornes();
        let (nbx, nbz) = blocs_par_cote(m);
        let b =
            |v: f64, c: f64, n: usize| ((v - c) / COTE_BLOC_M).floor().clamp(0.0, n as f64 - 1.0) as usize;
        let (x0, x1) = (
            b(centre[0] - rayon, coin[0], nbx),
            b(centre[0] + rayon, coin[0], nbx),
        );
        let (z0, z1) = (
            b(centre[1] - rayon, coin[1], nbz),
            b(centre[1] + rayon, coin[1], nbz),
        );
        (z0..=z1).flat_map(|z| (x0..=x1).map(move |x| (x, z))).collect()
    }

    /// Un coup de pinceau : `surface` (`None` : gomme) dans un disque. `durete` (0 à 1) : part du rayon peinte à
    /// pleine force (au-delà, fondu jusqu'au bord) ; `force` (0 à 1) : part du chemin parcourue à chaque coup.
    /// Au-delà de [`MAX_BLOCS`], les blocs neufs ne sont pas créés (renvoie `false`).
    pub fn peindre(
        &mut self,
        m: &Manifeste,
        surface: Option<Surface>,
        centre: P2,
        rayon: f64,
        durete: f64,
        force: f64,
    ) -> bool {
        let rayon = rayon.clamp(RAYON_MIN_M, RAYON_MAX_M);
        let (durete, force) = (durete.clamp(0.0, 1.0), force.clamp(0.0, 1.0));
        if !(centre[0].is_finite() && centre[1].is_finite()) || force <= 0.0 {
            return true;
        }
        let mut complet = true;
        let coup = self.version;
        let (coin, _) = m.bornes();
        let (nbx, nbz) = blocs_par_cote(m);
        let (tx_max, tz_max) = ((nbx * COTE_BLOC) as i64, (nbz * COTE_BLOC) as i64);
        let (a, b) = (
            texel_de(m, [centre[0] - rayon, centre[1] - rayon]),
            texel_de(m, [centre[0] + rayon, centre[1] + rayon]),
        );
        for k in Self::blocs_disque(m, centre, rayon) {
            let existe = self.blocs.contains_key(&k);
            if !existe && (surface.is_none() || self.blocs.len() >= MAX_BLOCS) {
                complet &= surface.is_none();
                continue;
            }
            let mut bloc = self.blocs.remove(&k).unwrap_or_else(Bloc::vide);
            let (ox, oz) = ((k.0 * COTE_BLOC) as i64, (k.1 * COTE_BLOC) as i64);
            let mut change = false;
            for tz in a.1.max(oz).max(0)..=b.1.min(oz + COTE_BLOC as i64 - 1).min(tz_max - 1) {
                for tx in a.0.max(ox).max(0)..=b.0.min(ox + COTE_BLOC as i64 - 1).min(tx_max - 1) {
                    let c = [
                        coin[0] + (tx as f64 + 0.5) * RESOLUTION_M,
                        coin[1] + (tz as f64 + 0.5) * RESOLUTION_M,
                    ];
                    let d = mcf_geo::distance(c, centre) / rayon;
                    if d >= 1.0 {
                        continue;
                    }
                    let w = (1.0 - lisse(durete, 1.0, d)) * force;
                    if w <= 0.0 {
                        continue;
                    }
                    let t = &mut bloc.texels[(tz - oz) as usize * COTE_BLOC + (tx - ox) as usize];
                    change |= appliquer(t, surface, w, tirage(tx, tz, coup));
                }
            }
            if change {
                self.version += 1;
                self.versions.insert(k, self.version);
            }
            // Un bloc gommé jusqu'au bout n'est pas remis (sa version a changé : l'affichage le retire).
            if !bloc.est_vide() {
                self.blocs.insert(k, bloc);
            }
        }
        complet
    }

    /// Surface sous `p` (texel le plus proche) et sa couverture (0 à 1). `None` : terrain nu.
    pub fn surface(&self, m: &Manifeste, p: P2) -> Option<(Surface, f32)> {
        let (tx, tz) = texel_de(m, p);
        if tx < 0 || tz < 0 {
            return None;
        }
        let (tx, tz) = (tx as usize, tz as usize);
        let t = self
            .blocs
            .get(&(tx / COTE_BLOC, tz / COTE_BLOC))?
            .texel(tx % COTE_BLOC, tz % COTE_BLOC);
        Surface::depuis_code(t[0])
            .filter(|_| t[1] > 0)
            .map(|s| (s, f32::from(t[1]) / 255.0))
    }

    /// Adhérence relative sous `p` : celle du revêtement peint, mêlée à `adherence_terrain` (terrain nu : herbe,
    /// roche…) selon sa couverture, au `mouillage` donné (0 à 1). Même référence que [`Surface::adherence`].
    pub fn adherence(&self, m: &Manifeste, p: P2, adherence_terrain: f32, mouillage: f32) -> f32 {
        match self.surface(m, p) {
            Some((s, couverture)) => {
                adherence_terrain + (s.adherence_a(mouillage) - adherence_terrain) * couverture
            }
            None => adherence_terrain,
        }
    }

    /// Remplit `sortie` (`largeur × hauteur` texels `[code, couverture]`, par lignes) avec la peinture du rectangle de
    /// texels globaux qui commence à `premier`. Hors carte ou non peint : `[0, 0]`.
    pub fn remplir(&self, premier: (i64, i64), largeur: usize, hauteur: usize, sortie: &mut [[u8; 2]]) {
        sortie.fill([0, 0]);
        if sortie.len() < largeur * hauteur {
            return;
        }
        let (fin_x, fin_z) = (premier.0 + largeur as i64, premier.1 + hauteur as i64);
        let cb = COTE_BLOC as i64;
        let (bx0, bz0) = (premier.0.max(0) / cb, premier.1.max(0) / cb);
        let (bx1, bz1) = ((fin_x - 1).max(0) / cb, (fin_z - 1).max(0) / cb);
        for bz in bz0..=bz1 {
            for bx in bx0..=bx1 {
                let Some(bloc) = self.blocs.get(&(bx as usize, bz as usize)) else {
                    continue;
                };
                let (ox, oz) = (bx * cb, bz * cb);
                for z in oz.max(premier.1)..(oz + cb).min(fin_z) {
                    let ligne = &bloc.texels[((z - oz) as usize) * COTE_BLOC..][..COTE_BLOC];
                    let x0 = ox.max(premier.0);
                    let x1 = (ox + cb).min(fin_x);
                    if x1 <= x0 {
                        continue;
                    }
                    let dst = (z - premier.1) as usize * largeur + (x0 - premier.0) as usize;
                    sortie[dst..dst + (x1 - x0) as usize]
                        .copy_from_slice(&ligne[(x0 - ox) as usize..(x1 - ox) as usize]);
                }
            }
        }
    }

    /// Vérifie que les blocs sont dans la carte et en nombre borné.
    pub fn valider(&self, m: &Manifeste) -> Result<(), String> {
        if self.blocs.len() > MAX_BLOCS {
            return Err(format!("trop de blocs peints (max {MAX_BLOCS})"));
        }
        let (nbx, nbz) = blocs_par_cote(m);
        if let Some(k) = self.blocs.keys().find(|k| k.0 >= nbx || k.1 >= nbz) {
            return Err(format!("bloc de peinture {k:?} hors de la carte"));
        }
        Ok(())
    }
}

/// Nom du fichier d'un bloc.
pub fn nom_fichier(k: (usize, usize)) -> String {
    format!("p_{:03}_{:03}.png", k.0, k.1)
}

/// Bloc d'un nom de fichier `p_X_Z.png` (chiffres seulement), sinon `None`.
pub fn bloc_du_nom(nom: &str) -> Option<(usize, usize)> {
    let corps = nom.strip_prefix("p_")?.strip_suffix(".png")?;
    let (x, z) = corps.split_once('_')?;
    let chiffres = |s: &str| !s.is_empty() && s.len() <= 6 && s.bytes().all(|b| b.is_ascii_digit());
    if !(chiffres(x) && chiffres(z)) {
        return None;
    }
    Some((x.parse().ok()?, z.parse().ok()?))
}

/// Encode un bloc en PNG (gris = code, alpha = couverture).
pub fn encoder_bloc(b: &Bloc) -> Result<Vec<u8>, String> {
    let mut sortie = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut sortie, COTE_BLOC as u32, COTE_BLOC as u32);
        enc.set_color(png::ColorType::GrayscaleAlpha);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(b.texels.as_flattened())
            .map_err(|e| e.to_string())?;
        w.finish().map_err(|e| e.to_string())?;
    }
    Ok(sortie)
}

/// Décode un bloc PNG non fiable : format vérifié dans l'en-tête avant décodage, codes connus seulement. Une
/// couverture nulle remet le code à 0 ; un code 0 avec une couverture est refusé.
pub fn decoder_bloc(octets: &[u8]) -> Result<Bloc, String> {
    let mut dec = png::Decoder::new(Cursor::new(octets));
    dec.set_limits(png::Limits {
        bytes: COTE_BLOC * COTE_BLOC * 2 + 1024,
    });
    let mut lecteur = dec.read_info().map_err(|e| e.to_string())?;
    let info = lecteur.info();
    if info.width as usize != COTE_BLOC
        || info.height as usize != COTE_BLOC
        || info.color_type != png::ColorType::GrayscaleAlpha
        || info.bit_depth != png::BitDepth::Eight
    {
        return Err(format!(
            "bloc de peinture attendu : {COTE_BLOC}×{COTE_BLOC}, gris + alpha 8 bits"
        ));
    }
    let mut tampon = vec![0u8; COTE_BLOC * COTE_BLOC * 2];
    lecteur.next_frame(&mut tampon).map_err(|e| e.to_string())?;
    let mut b = Bloc::vide();
    for (t, p) in b.texels.iter_mut().zip(tampon.as_chunks::<2>().0) {
        let [code, cov] = *p;
        if code as usize > NB_SURFACES {
            return Err(format!("code de surface inconnu : {code}"));
        }
        if code == 0 && cov != 0 {
            return Err("couverture sans surface".into());
        }
        *t = if cov == 0 { [0, 0] } else { [code, cov] };
    }
    if b.est_vide() {
        return Err("bloc de peinture vide".into());
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifeste() -> Manifeste {
        Manifeste::nouveau("peinture", 512.0)
    }

    #[test]
    fn pinceau_peint_puis_gomme() {
        let m = manifeste();
        let mut p = Peinture::default();
        assert!(p.peindre(&m, Some(Surface::Dalles), [10.0, 10.0], 4.0, 1.0, 1.0));
        assert_eq!(p.surface(&m, [10.0, 10.0]), Some((Surface::Dalles, 1.0)));
        assert_eq!(p.surface(&m, [10.0, 15.0]), None, "hors du disque");
        // Une autre surface par-dessus, à pleine force : elle remplace.
        p.peindre(&m, Some(Surface::Gravier), [10.0, 10.0], 1.0, 1.0, 1.0);
        assert_eq!(p.surface(&m, [10.0, 10.0]).map(|s| s.0), Some(Surface::Gravier));
        assert_eq!(p.surface(&m, [13.0, 10.0]).map(|s| s.0), Some(Surface::Dalles));
        // Gomme partout : plus aucun bloc.
        p.peindre(&m, None, [10.0, 10.0], 10.0, 1.0, 1.0);
        assert_eq!(p.nb_blocs(), 0);
        assert!(p.blocs_changes_depuis(0).count() >= 1);
    }

    #[test]
    fn repeindre_ne_decouvre_jamais_le_terrain() {
        let m = manifeste();
        let mut p = Peinture::default();
        p.remplir_zone(
            &m,
            Some(Surface::Paves),
            &[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            0.0,
        );
        let compter = |p: &Peinture| {
            let mut tampon = vec![[0u8; 2]; 30 * 30];
            p.remplir(texel_de(&m, [2.5, 2.5]), 30, 30, &mut tampon);
            assert!(tampon.iter().all(|t| t[1] == 255), "couverture perdue");
            tampon.iter().filter(|t| t[0] == Surface::Gravier.code()).count()
        };
        // Pinceau doux à mi-force : une partie des texels passe au gravier, aucun ne découvre le terrain.
        p.peindre(&m, Some(Surface::Gravier), [10.0, 10.0], 20.0, 1.0, 0.5);
        let un = compter(&p);
        assert!((300..600).contains(&un), "{un} texels sur 900 à 50 %");
        // Les coups suivants gagnent d'autres texels.
        for _ in 0..6 {
            p.peindre(&m, Some(Surface::Gravier), [10.0, 10.0], 20.0, 1.0, 0.5);
        }
        let sept = compter(&p);
        assert!(sept > 850, "{sept} texels après 7 coups");
    }

    #[test]
    fn adherence_lue_par_le_jeu() {
        let m = manifeste();
        let mut p = Peinture::default();
        p.peindre(&m, Some(Surface::Sable), [0.0, 0.0], 4.0, 1.0, 1.0);
        // Terrain nu : l'adhérence du terrain, quel que soit le mouillage passé.
        assert_eq!(p.adherence(&m, [50.0, 50.0], 0.55, 1.0), 0.55);
        // Sable plein, sec puis détrempé (il se tasse : un peu plus d'adhérence).
        assert_eq!(p.adherence(&m, [0.1, 0.1], 0.55, 0.0), Surface::Sable.adherence());
        assert_eq!(
            p.adherence(&m, [0.1, 0.1], 0.55, 1.0),
            Surface::Sable.adherence_mouillee()
        );
        // Valeurs bornées et cohérentes pour toutes les surfaces.
        for s in Surface::TOUTES {
            for mouillage in [-1.0, 0.0, 0.5, 1.0, 3.0, f32::NAN] {
                let a = s.adherence_a(mouillage);
                assert!((0.3..=1.0).contains(&a), "{} à {mouillage} : {a}", s.nom());
            }
            assert!(!s.son().is_empty());
        }
        assert!(Surface::Paves.adherence_mouillee() < Surface::Paves.adherence());
        // Couverture partielle : entre le terrain et le revêtement.
        p.peindre(&m, Some(Surface::Bitume), [100.0, 100.0], 10.0, 0.0, 0.3);
        let a = p.adherence(&m, [100.1, 100.1], 0.5, 0.0);
        assert!(a > 0.5 && a < 1.0, "{a}");
    }

    #[test]
    fn fondu_et_force_progressive() {
        let m = manifeste();
        let mut p = Peinture::default();
        p.peindre(&m, Some(Surface::Bitume), [0.0, 0.0], 10.0, 0.0, 0.3);
        let centre = p.surface(&m, [0.1, 0.1]).expect("peint").1;
        let bord = p.surface(&m, [8.0, 0.1]).map_or(0.0, |s| s.1);
        assert!(centre > bord && centre < 0.5, "centre {centre}, bord {bord}");
        for _ in 0..40 {
            p.peindre(&m, Some(Surface::Bitume), [0.0, 0.0], 10.0, 0.0, 0.3);
        }
        assert_eq!(p.surface(&m, [0.1, 0.1]), Some((Surface::Bitume, 1.0)));
    }

    #[test]
    fn peinture_sur_plusieurs_blocs_et_bords_de_carte() {
        let m = manifeste();
        let mut p = Peinture::default();
        // Coin nord-ouest de la carte (-256, -256) : le disque déborde, seuls les texels dans la carte sont peints.
        p.peindre(&m, Some(Surface::Sable), [-256.0, -256.0], 3.0, 1.0, 1.0);
        assert_eq!(p.nb_blocs(), 1);
        // À cheval sur quatre blocs (frontières tous les 64 m depuis le coin).
        p.peindre(&m, Some(Surface::Quai), [-128.0, -128.0], 5.0, 1.0, 1.0);
        assert_eq!(p.nb_blocs(), 5);
        p.valider(&m).expect("valide");
        let mut tampon = vec![[0u8; 2]; 40 * 40];
        let t = texel_de(&m, [-138.0, -138.0]);
        p.remplir(t, 40, 40, &mut tampon);
        let centre = tampon[20 * 40 + 20];
        assert_eq!(centre, [Surface::Quai.code(), 255]);
        assert_eq!(tampon[0], [0, 0]);
    }

    #[test]
    fn aller_retour_png_et_pieges() {
        let m = manifeste();
        let mut p = Peinture::default();
        p.peindre(&m, Some(Surface::Paves), [5.0, 5.0], 6.0, 0.5, 0.7);
        let (k, b) = p.blocs().next().map(|(k, b)| (*k, b.clone())).expect("bloc");
        let octets = encoder_bloc(&b).expect("png");
        assert_eq!(decoder_bloc(&octets).expect("relu"), b);
        assert_eq!(bloc_du_nom(&nom_fichier(k)), Some(k));
        for nom in [
            "p_1_2.json",
            "p_-1_2.png",
            "p_1.png",
            "x_1_2.png",
            "p_1_2_3.png",
            "p__2.png",
        ] {
            assert_eq!(bloc_du_nom(nom), None, "{nom}");
        }
        // Code inconnu, couverture sans surface, mauvaise taille.
        let mut faux = b.clone();
        faux.texels[0] = [9, 200];
        assert!(decoder_bloc(&encoder_bloc(&faux).expect("png")).is_err());
        faux.texels[0] = [0, 200];
        assert!(decoder_bloc(&encoder_bloc(&faux).expect("png")).is_err());
        assert!(decoder_bloc(b"pas un png").is_err());
        assert!(decoder_bloc(&encoder_bloc(&Bloc::vide()).expect("png")).is_err());
        // Bloc hors de la carte.
        let mut hors = Peinture::default();
        hors.poser((999, 0), Some(b));
        assert!(hors.valider(&m).is_err());
    }

    #[test]
    fn zone_remplie_avec_fondu_et_gommee() {
        let m = manifeste();
        let mut p = Peinture::default();
        let place = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
        assert!(p.remplir_zone(&m, Some(Surface::Dalles), &place, 2.0));
        assert_eq!(p.surface(&m, [10.0, 5.0]), Some((Surface::Dalles, 1.0)));
        let bord = p.surface(&m, [10.0, 0.3]).expect("bord peint").1;
        assert!(bord < 0.5, "fondu du bord : {bord}");
        assert_eq!(p.surface(&m, [21.0, 5.0]), None, "hors de la zone");
        // Bords qui se croisent, point hors carte : refusés sans rien peindre.
        assert!(valider_zone(&m, &[[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]]).is_err());
        assert!(valider_zone(&m, &[[0.0, 0.0], [900.0, 0.0], [0.0, 10.0]]).is_err());
        p.remplir_zone(&m, None, &place, 0.0);
        assert_eq!(p.nb_blocs(), 0);
    }

    #[test]
    fn plafond_de_blocs() {
        let m = Manifeste::nouveau("grande", 16384.0);
        let mut p = Peinture::default();
        for i in 0..MAX_BLOCS {
            let k = (i % 256, i / 256);
            let mut b = Bloc::vide();
            b.texels[0] = [1, 255];
            p.poser(k, Some(b));
        }
        assert!(!p.peindre(&m, Some(Surface::Bitume), [8000.0, 8000.0], 2.0, 1.0, 1.0));
        assert_eq!(p.nb_blocs(), MAX_BLOCS);
    }
}

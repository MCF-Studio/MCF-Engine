//! Sols des biomes (consigne N2) : chaque biome peint dans l'onglet Nature peint aussi son sol (forêt : humus et
//! feuilles mortes, désert : sable rouge et grès…), et le terrain reçoit une vraie neige (couleur, relief, ORM).
//!
//! - Textures : couches [`PREMIERE_COUCHE`] et suivantes des tableaux du sol (`sol_peint`), après les huit
//!   revêtements peints. Poly Haven (CC0), réduites à la taille des revêtements, dans `assets/textures/sol/<clé>/`.
//! - Données : une image de 4 m par texel par tuile de terrain (la résolution de la densité peinte) : R = code du sol
//!   de biome, G = densité du biome le plus fort. 32 Kio pour une tuile de 512 m. Le shader (`materiau_meteo.wesl`,
//!   `sol_biome`) mélange les quatre texels voisins, bord déformé par un bruit basse fréquence.
//! - Une tuile n'est refaite que si la signature de sa densité peinte change (un coup de pinceau ne refait que les
//!   tuiles qu'il touche).
//! - Le jeu n'active pas encore ces sols (ses tableaux ont 8 couches) : intégration par Engine (`mcf_monde`).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use bevy::prelude::*;
use mcf_carte::relief::Relief;
use mcf_meteo::materiau_meteo::{COUCHES_SOL, SOLS_BIOME, UniformesSol};
use mcf_vegetation::{VegetationCarte, densite::TEXEL_M};

use mcf_carte::peinture::NB_SURFACES;
use mcf_monde::rendu::{TUILE, revetement};

/// Rang de la première couche des sols de biome dans les tableaux.
pub const PREMIERE_COUCHE: usize = NB_SURFACES;

/// Une couche de sol de la nature : clé (dossier), répétition (m), porosité, relief, sans motif.
pub struct CoucheNature {
    /// Dossier des textures dans `assets/textures/sol`.
    pub cle: &'static str,
    repetition: f32,
    porosite: f32,
    relief: f32,
    sans_motif: bool,
}

const fn couche(cle: &'static str, repetition: f32, porosite: f32, relief: f32) -> CoucheNature {
    CoucheNature {
        cle,
        repetition,
        porosite,
        relief,
        sans_motif: true,
    }
}

/// Couches de la nature, dans l'ordre des tableaux (rang = [`PREMIERE_COUCHE`] + indice).
pub const COUCHES: [CoucheNature; 12] = [
    couche("forest_ground_04", 3.0, 1.0, 0.45), // 0
    couche("leaves_forest_ground", 2.5, 1.0, 0.35),
    couche("leafy_grass", 2.5, 1.0, 0.3),
    couche("sparse_grass", 3.0, 1.0, 0.3),
    couche("withered_grass", 3.0, 1.0, 0.3),
    couche("red_sand", 4.0, 1.0, 0.25), // 5
    couche("sandstone_cracks", 4.0, 0.6, 0.5),
    couche("dark_rock_02", 4.0, 0.3, 0.6),
    couche("rock_boulder_dry", 4.0, 0.3, 0.6),
    couche("snow_02", 4.0, 0.8, 0.3), // 9 : neige A
    couche("snow_01", 4.0, 0.8, 0.3), // neige B (plaques)
    couche("snow_05", 3.0, 0.8, 0.4), // neige C (pentes fortes)
];

/// Couches de neige (indices dans [`COUCHES`]).
const NEIGE: [usize; 3] = [9, 10, 11];

/// Sol de chaque biome des palettes : (identifiant, couche A, couche B, part de B). Le code écrit dans l'image est
/// le rang dans cette table + 1. Un biome absent de la table n'a pas de sol (son terrain reste tel quel).
const SOLS: [(&str, usize, usize, f32); 5] = [
    ("campagne", 0, 1, 0.45),
    ("prairie", 2, 3, 0.3),
    ("bord_de_route", 3, 4, 0.5),
    ("desert", 5, 6, 0.35),
    ("montagne", 7, 8, 0.5),
];

const _: () = assert!(PREMIERE_COUCHE + COUCHES.len() <= COUCHES_SOL);
const _: () = assert!(SOLS.len() <= SOLS_BIOME);

/// Code du sol d'un biome (1 à `SOLS.len()`), `None` s'il n'en a pas.
fn code(biome: &str) -> Option<u8> {
    SOLS.iter()
        .position(|(id, ..)| *id == biome)
        .and_then(|i| u8::try_from(i + 1).ok())
}

/// Complète les uniformes du sol : réglages des couches de la nature, table des sols de biome, placement de l'image
/// des biomes (`w = 0` : inactive) et neige PBR.
pub fn completer(u: &mut UniformesSol, placement_biomes: Vec4) {
    for (i, c) in COUCHES.iter().enumerate() {
        u.couches[PREMIERE_COUCHE + i] = Vec4::new(
            1.0 / c.repetition,
            c.porosite,
            c.relief,
            f32::from(u8::from(c.sans_motif)),
        );
    }
    for (i, (_, a, b, part)) in SOLS.iter().enumerate() {
        u.sols_biome[i] = Vec4::new(
            (PREMIERE_COUCHE + a) as f32,
            (PREMIERE_COUCHE + b) as f32,
            *part,
            1.0,
        );
    }
    u.biomes = placement_biomes;
    u.neige = Vec4::new(
        (PREMIERE_COUCHE + NEIGE[0]) as f32,
        (PREMIERE_COUCHE + NEIGE[1]) as f32,
        (PREMIERE_COUCHE + NEIGE[2]) as f32,
        1.0,
    );
}

/// Image des biomes d'une tuile.
pub struct ImageBiomes {
    /// Texels `[code, densité]`, ligne par ligne.
    pub texels: Vec<[u8; 2]>,
    /// Largeur (texels).
    pub largeur: usize,
    /// Hauteur (texels).
    pub hauteur: usize,
    /// Coin du premier texel (m), texels par mètre, 1.
    pub placement: Vec4,
}

/// Image des biomes de la tuile `k` (premier échantillon), `None` si aucun biome à sol n'y est peint. Un texel de
/// marge de chaque côté (mélange des voisins au bord de la tuile).
pub fn image(v: &VegetationCarte, relief: &Relief, k: (usize, usize)) -> Option<ImageBiomes> {
    let biomes: Vec<(u8, &mcf_vegetation::CoucheDensite)> = v
        .biomes
        .iter()
        .filter_map(|(id, b)| Some((code(id)?, &b.densite)))
        .filter(|(_, d)| !d.is_empty())
        .collect();
    if biomes.is_empty() {
        return None;
    }
    let coin = revetement::coin_tuile(relief, k);
    let cote = revetement::cote_tuile(relief);
    let n = (cote / f64::from(TEXEL_M)).ceil() as usize + 2;
    let x0 = coin[0] as f32 - TEXEL_M;
    let z0 = coin[1] as f32 - TEXEL_M;
    let mut texels = vec![[0u8; 2]; n * n];
    let mut peint = false;
    for j in 0..n {
        for i in 0..n {
            let x = x0 + (i as f32 + 0.5) * TEXEL_M;
            let z = z0 + (j as f32 + 0.5) * TEXEL_M;
            let mut meilleur = (0u8, 0.0f32);
            for (c, d) in &biomes {
                let f = d.facteur_m(x, z);
                if f > meilleur.1 {
                    meilleur = (*c, f);
                }
            }
            if meilleur.1 > 0.0 {
                peint = true;
                texels[j * n + i] = [meilleur.0, (meilleur.1 * 255.0).round().clamp(1.0, 255.0) as u8];
            }
        }
    }
    peint.then(|| ImageBiomes {
        texels,
        largeur: n,
        hauteur: n,
        placement: Vec4::new(x0, z0, 1.0 / TEXEL_M, 1.0),
    })
}

/// Signature de la densité peinte (biomes à sol) par tuile de terrain : une tuile dont la signature change est à
/// refaire. Coût : proportionnel à la surface peinte (une cellule de 64 m = 256 octets hachés).
pub fn signatures(v: &VegetationCarte, relief: &Relief) -> HashMap<(usize, usize), u64> {
    let cote = revetement::cote_tuile(relief);
    let nx = relief.nx.saturating_sub(1).div_ceil(TUILE);
    let nz = relief.nz.saturating_sub(1).div_ceil(TUILE);
    let cellule_m = f64::from(mcf_vegetation::CM_PAR_CELLULE) / 100.0;
    let mut hacheurs: HashMap<(usize, usize), std::collections::hash_map::DefaultHasher> = HashMap::new();
    for (id, b) in &v.biomes {
        let Some(c) = code(id) else {
            continue;
        };
        for (cel, tuile) in b.densite.tuiles() {
            // Coins de la cellule, avec la marge d'un texel de l'image ; une cellule peut toucher plusieurs tuiles.
            let marge = f64::from(TEXEL_M);
            let ax = f64::from(cel.x) * cellule_m - marge;
            let az = f64::from(cel.z) * cellule_m - marge;
            let bx = ax + cellule_m + 2.0 * marge;
            let bz = az + cellule_m + 2.0 * marge;
            let ti = |v: f64, o: f64| ((v - o) / cote).floor();
            let (i0, i1) = (ti(ax, relief.origine[0]), ti(bx, relief.origine[0]));
            let (j0, j1) = (ti(az, relief.origine[1]), ti(bz, relief.origine[1]));
            let mut j = j0;
            while j <= j1 {
                let mut i = i0;
                while i <= i1 {
                    if i >= 0.0 && j >= 0.0 && (i as usize) < nx && (j as usize) < nz {
                        let k = (i as usize * TUILE, j as usize * TUILE);
                        let h = hacheurs.entry(k).or_default();
                        (c, cel.x, cel.z).hash(h);
                        tuile.hash(h);
                    }
                    i += 1.0;
                }
                j += 1.0;
            }
        }
    }
    hacheurs.into_iter().map(|(k, h)| (k, h.finish())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biomes_des_palettes_ont_un_sol() {
        let palettes = mcf_carte::io::lire_palettes(
            &super::super::bibliotheque::racine_assets()
                .join("nature")
                .join("biomes.json"),
        )
        .expect("palettes");
        for id in palettes.biomes.keys() {
            assert!(code(id).is_some(), "biome sans sol : {id}");
        }
    }

    #[test]
    fn uniformes_completes() {
        let mut u = UniformesSol::default();
        completer(&mut u, Vec4::new(1.0, 2.0, 0.25, 1.0));
        assert_eq!(u.biomes.w, 1.0);
        assert_eq!(u.neige.w, 1.0);
        assert!(u.neige.z < COUCHES_SOL as f32);
        for (i, s) in u.sols_biome.iter().enumerate().take(SOLS.len()) {
            assert_eq!(s.w, 1.0, "code {}", i + 1);
            assert!(s.x >= PREMIERE_COUCHE as f32 && s.y < COUCHES_SOL as f32);
        }
        assert_eq!(u.sols_biome[SOLS.len()].w, 0.0);
    }

    #[test]
    fn textures_des_couches_presentes() {
        let racine = super::super::bibliotheque::racine_assets()
            .join("textures")
            .join("sol");
        for c in &COUCHES {
            for f in ["diff.jpg", "nor_gl.jpg", "arm.jpg"] {
                let p = racine.join(c.cle).join(f);
                assert!(p.is_file(), "texture absente : {}", p.display());
            }
        }
    }
}

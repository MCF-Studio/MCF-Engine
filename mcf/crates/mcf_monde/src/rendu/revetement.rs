//! Revêtement du terrain (B-04, étape 3 partie 2 de `mcf/docs/mcf-monde.md`) : routes et peinture du sol, repris de
//! l'éditeur (`conception/sol_peint.rs`, `conception/routes_peintes.rs`, 2026-12-09).
//!
//! - Les huit revêtements (Poly Haven, CC0) sont assemblés en trois tableaux de textures (couleur, normales, ARM),
//!   une couche par code de surface ([`tableau_textures`]).
//! - Chaque tuile de terrain ([`TUILE`] échantillons) qui contient de la peinture reçoit une petite image de peinture
//!   (2 octets par texel de 0,5 m, [`image_peinture`]) ; chaque tuile traversée par une route reçoit le dessin
//!   vectoriel de ses triangles ([`tampon_routes`]). Le matériau météo du terrain (`mcf_meteo::MateriauMeteo`) lit
//!   les deux : c'est le même shader dans l'éditeur et dans le jeu, donc le même dessin.
//! - L'éditeur garde sa mise à jour incrémentale (peinture en cours, Plan) et appelle ces fonctions. Le jeu ajoute
//!   [`McfRevetementPlugin`] : le monde est immuable, toutes les tuiles sont faites une fois par monde chargé.
//!
//! Lecture seule : rien n'est écrit, aucune donnée de joueur. Les données viennent de [`crate::Monde`] (carte déjà
//! validée par `mcf_carte`) ; les tampons sont plafonnés ([`MAX_VEC4_TUILE`]) : refus explicite, jamais de panique.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{
        Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
    },
    render::storage::ShaderBuffer,
};
use mcf_carte::Manifeste;
use mcf_carte::peinture::{self, NB_SURFACES, Peinture, Surface};
use mcf_carte::relief::Relief;
use mcf_carte::routes_peintes::DessinRoutes;
use mcf_geo::P2;
use mcf_meteo::materiau_meteo::{COUCHES_SOL, ExtensionMeteo, MateriauMeteo, UniformesSol};

use super::{EmpriseTerrain, MondeCharge, TUILE, TerrainSet};

/// Cellules par côté de tuile dans le tampon des routes ; elles accélèrent la recherche du shader, sans définir la
/// précision des contours.
pub const CELLULES: usize = 32;

/// Taille maximale du tampon des routes d'une tuile, en `Vec4` (16 Mio).
pub const MAX_VEC4_TUILE: usize = 1_048_576;

/// Portée par défaut du dessin routier depuis la caméra (m), la même que celle de l'éditeur.
pub const DISTANCE_ROUTES_M: f32 = 2000.0;

/// Tampon compact du dessin routier d'une tuile : en-tête, plages par cellule, indices groupés par quatre,
/// triangles. `ids` : indices des triangles de `dessin` qui touchent la tuile ; `origine` et `cote` : coin et côté de
/// la tuile (m).
pub fn tampon_routes(
    dessin: &DessinRoutes,
    ids: &[usize],
    origine: P2,
    cote: f64,
) -> Result<Vec<Vec4>, String> {
    let mut cases = vec![Vec::<u32>::new(); CELLULES * CELLULES];
    let pas = cote / CELLULES as f64;
    for (local, &id) in ids.iter().enumerate() {
        let [a, b] = dessin.triangles[id].bornes();
        let i = |p: f64, k: usize| (((p - origine[k]) / pas).floor().max(0.0) as usize).min(CELLULES - 1);
        for z in i(a[1] - 0.5, 1)..=i(b[1] + 0.5, 1) {
            for x in i(a[0] - 0.5, 0)..=i(b[0] + 0.5, 0) {
                let coin = [origine[0] + x as f64 * pas, origine[1] + z as f64 * pas];
                if !dessin.triangles[id].touche_rectangle(
                    [coin[0] - 0.5, coin[1] - 0.5],
                    [coin[0] + pas + 0.5, coin[1] + pas + 0.5],
                ) {
                    continue;
                }
                cases[z * CELLULES + x].push(local as u32);
            }
        }
    }
    let nombre: usize = cases.iter().map(Vec::len).sum();
    let listes = 1 + cases.len();
    let triangles = listes + nombre.div_ceil(4);
    let taille = triangles + ids.len() * 4;
    if taille > MAX_VEC4_TUILE {
        return Err("Dessin routier trop dense dans une tuile (limite 16 Mio).".into());
    }
    let mut r = vec![Vec4::ZERO; taille];
    r[0] = Vec4::new(listes as f32, triangles as f32, 0.0, 0.0);
    let mut curseur = 0;
    for (i, c) in cases.into_iter().enumerate() {
        r[1 + i] = Vec4::new(curseur as f32, c.len() as f32, 0.0, 0.0);
        for id in c {
            r[listes + curseur / 4][curseur % 4] = id as f32;
            curseur += 1;
        }
    }
    for (i, &id) in ids.iter().enumerate() {
        let t = &dessin.triangles[id];
        let p = t.points.map(|p| [p[0] - origine[0], p[1] - origine[1]]);
        let j = triangles + i * 4;
        // Distances signées sous forme affine, normalisées une seule fois côté CPU : le fragment
        // n'effectue plus trois racines carrées et divisions pour chaque triangle testé.
        for k in 0..3 {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let longueur = d[0].hypot(d[1]).max(1e-5);
            let n = [-d[1] / longueur, d[0] / longueur];
            r[j + k] = Vec4::new(n[0] as f32, n[1] as f32, (-n[0] * a[0] - n[1] * a[1]) as f32, 0.0);
        }
        r[j].w = t.surface as f32;
        r[j + 1].w = t.priorite as f32;
        r[j + 2].w = t.contours as f32;
        // Les traits blancs ont une couleur fixe. Le dernier vecteur borne alors le
        // lissage aux extrémités, dans le même repère local que les distances.
        r[j + 3] = if t.surface == mcf_carte::routes_peintes::BLANC {
            let [a, b] = t.bornes();
            Vec4::new(
                (a[0] - origine[0]) as f32,
                (a[1] - origine[1]) as f32,
                (b[0] - origine[0]) as f32,
                (b[1] - origine[1]) as f32,
            )
        } else {
            let c = Color::srgb_u8(t.couleur_plan[0], t.couleur_plan[1], t.couleur_plan[2]).to_linear();
            Vec4::new(c.red, c.green, c.blue, 0.0)
        };
    }
    Ok(r)
}

/// Zone du tampon des routes (uniforme `routes_zone` du matériau) : coin XZ de la tuile, côté d'une cellule, nombre
/// de cellules par côté.
pub fn zone_routes(origine: P2, cote: f64) -> Vec4 {
    Vec4::new(
        origine[0] as f32,
        origine[1] as f32,
        (cote / CELLULES as f64) as f32,
        CELLULES as f32,
    )
}

/// Côté d'une tuile de terrain (m).
pub fn cote_tuile(relief: &Relief) -> f64 {
    TUILE as f64 * relief.resolution
}

/// Coin XZ (m) de la tuile de premier échantillon `k`.
pub fn coin_tuile(relief: &Relief, k: (usize, usize)) -> P2 {
    let cote = cote_tuile(relief);
    [
        relief.origine[0] + k.0 as f64 / TUILE as f64 * cote,
        relief.origine[1] + k.1 as f64 / TUILE as f64 * cote,
    ]
}

/// Triangles du dessin par tuile de terrain, clé = premier échantillon de la tuile (comme [`EmpriseTerrain`]).
pub fn routes_par_tuile(dessin: &DessinRoutes, relief: &Relief) -> BTreeMap<(usize, usize), Vec<usize>> {
    let dimensions = (
        (relief.nx.saturating_sub(1)).div_ceil(TUILE),
        (relief.nz.saturating_sub(1)).div_ceil(TUILE),
    );
    dessin
        .tuiles(relief.origine, cote_tuile(relief), dimensions)
        .into_iter()
        .map(|((x, z), ids)| ((x * TUILE, z * TUILE), ids))
        .collect()
}

/// Réglages de rendu d'un revêtement : répétition de la texture (m), porosité (mouillé, 0 à 1) et relief (mélange
/// par hauteur, 0 à 1 : à la jonction de deux revêtements, le plus en relief passe devant ; au bord de la peinture,
/// ses reliefs débordent sur le terrain) et absence de motif (texture relue tournée par plaques contre la répétition
/// visible ; pas pour les pavés, dalles, plaques de béton ni pierres de quai, dont les joints doivent rester alignés).
pub fn reglage(s: Surface) -> (f32, f32, f32, bool) {
    match s {
        Surface::Bitume => (3.0, 0.6, 0.1, true),
        Surface::Gravier => (2.0, 1.0, 0.5, true),
        Surface::Dalles => (2.5, 0.35, 0.4, false),
        Surface::Paves => (2.0, 0.45, 0.6, false),
        Surface::Beton => (3.0, 0.5, 0.15, false),
        Surface::Terre => (3.0, 1.0, 0.3, true),
        Surface::Sable => (3.0, 1.0, 0.25, true),
        Surface::Quai => (3.0, 0.4, 0.4, false),
    }
}

/// Uniformes des couches (répétition, porosité, relief, absence de motif) et placement de la peinture.
pub fn uniformes_sol(placement: Vec4) -> UniformesSol {
    let mut u = UniformesSol {
        peinture: placement,
        ..default()
    };
    for (i, s) in Surface::TOUTES
        .into_iter()
        .enumerate()
        .take(COUCHES_SOL.min(NB_SURFACES))
    {
        let (repetition, porosite, relief, sans_motif) = reglage(s);
        u.couches[i] = Vec4::new(
            1.0 / repetition,
            porosite,
            relief,
            f32::from(u8::from(sans_motif)),
        );
    }
    u
}

/// Chaîne de mipmaps d'une image RGBA 8 bits `largeur × hauteur` (niveau 0 compris, niveaux concaténés), moyenne
/// 2 × 2 (en lumière linéaire si `srgb`). `None` si les données ne correspondent pas à la taille.
pub fn mipmaps(rgba: &[u8], largeur: u32, hauteur: u32, srgb: bool) -> Option<(Vec<u8>, u32)> {
    chaine_mipmaps(rgba, largeur, hauteur, srgb, None)
}

/// Comme [`mipmaps`], pour une texture à découpe alpha (`AlphaMode::Mask(seuil)` : feuillage, grillage). Une moyenne
/// simple fait deux défauts au loin (N3-1) :
/// - l'alpha moyen passe sous le seuil : les feuilles disparaissent, la couronne devient creuse ;
/// - la couleur des texels transparents (souvent noire) entre dans la moyenne : la couronne devient sombre.
///
/// Ici la couleur est moyennée avec l'alpha pour poids, et l'alpha de chaque niveau est multiplié par le facteur qui
/// garde la part de texels au-dessus du seuil égale à celle du niveau 0 (« alpha coverage », I. Castaño).
pub fn mipmaps_decoupe(
    rgba: &[u8],
    largeur: u32,
    hauteur: u32,
    srgb: bool,
    seuil: f32,
) -> Option<(Vec<u8>, u32)> {
    chaine_mipmaps(rgba, largeur, hauteur, srgb, Some(seuil))
}

/// Part des texels (RGBA 8 bits) dont l'alpha passe le seuil de découpe (`alpha >= seuil`, comme le shader de Bevy).
fn couverture(rgba: &[u8], seuil: f32) -> f32 {
    let n = rgba.len() / 4;
    if n == 0 {
        return 0.0;
    }
    let gardes = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| f32::from(p[3]) / 255.0 >= seuil)
        .count();
    gardes as f32 / n as f32
}

/// Multiplie l'alpha du niveau (RGBA 8 bits) par le facteur qui donne la part `cible` de texels au-dessus du `seuil`
/// (recherche par dichotomie sur l'histogramme de l'alpha). Seuil hors de ]0, 1] : niveau laissé tel quel.
fn conserver_couverture(niveau: &mut [u8], seuil: f32, cible: f32) {
    let n = niveau.len() / 4;
    if n == 0 || seuil.is_nan() || seuil <= 0.0 || seuil > 1.0 {
        return;
    }
    let mut histo = [0u32; 256];
    for p in niveau.as_chunks::<4>().0 {
        histo[usize::from(p[3])] += 1;
    }
    let echelle = |a: usize, s: f32| -> u8 { (a as f32 * s).round().min(255.0) as u8 };
    let part = |s: f32| -> f32 {
        let gardes: u32 = histo
            .iter()
            .enumerate()
            .filter(|&(a, _)| f32::from(echelle(a, s)) / 255.0 >= seuil)
            .map(|(_, &k)| k)
            .sum();
        gardes as f32 / n as f32
    };
    // `part` croît avec le facteur ; à 255, tout alpha non nul passe le seuil.
    let (mut bas, mut haut) = (0.0_f32, 255.0_f32);
    for _ in 0..24 {
        let milieu = 0.5 * (bas + haut);
        if part(milieu) < cible {
            bas = milieu;
        } else {
            haut = milieu;
        }
    }
    let s = if (part(bas) - cible).abs() < (part(haut) - cible).abs() {
        bas
    } else {
        haut
    };
    for p in niveau.as_chunks_mut::<4>().0 {
        p[3] = echelle(usize::from(p[3]), s);
    }
}

// Nombre exact d'octets RGBA, y compris les niveaux rectangulaires et impairs.
// Le tableau reçoit toutes les couches, sans doublement de capacité à mi-parcours.
fn octets_chaine(mut l: usize, mut h: usize) -> Option<usize> {
    if l == 0 || h == 0 {
        return None;
    }
    let mut total = 0usize;
    loop {
        total = total.checked_add(l.checked_mul(h)?.checked_mul(4)?)?;
        if l == 1 && h == 1 {
            return Some(total);
        }
        l = (l / 2).max(1);
        h = (h / 2).max(1);
    }
}

/// Chaîne de mipmaps ; `decoupe` = seuil d'une texture à découpe alpha (voir [`mipmaps_decoupe`]).
fn chaine_mipmaps(
    rgba: &[u8],
    largeur: u32,
    hauteur: u32,
    srgb: bool,
    decoupe: Option<f32>,
) -> Option<(Vec<u8>, u32)> {
    let (mut l, mut h) = (largeur as usize, hauteur as usize);
    if l == 0 || h == 0 || rgba.len() != l.checked_mul(h)?.checked_mul(4)? {
        return None;
    }
    let vers_lin: Vec<f32> = (0..256)
        .map(|v| {
            let c = v as f32 / 255.0;
            if srgb {
                Color::srgb(c, c, c).to_linear().red
            } else {
                c
            }
        })
        .collect();
    let depuis_lin = |x: f32| -> u8 {
        let c = if srgb {
            Srgba::from(LinearRgba::rgb(x, x, x)).red
        } else {
            x
        };
        (c.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    let cible = decoupe.map(|s| couverture(rgba, s));
    let mut sortie = Vec::new();
    sortie.try_reserve_exact(octets_chaine(l, h)?).ok()?;
    sortie.extend_from_slice(rgba);
    let mut debut = 0;
    let mut niveaux = 1;
    while l > 1 || h > 1 {
        let (nl, nh) = ((l / 2).max(1), (h / 2).max(1));
        let mut niveau = Vec::with_capacity(nl * nh * 4);
        for y in 0..nh {
            for x in 0..nl {
                let (x0, y0) = ((2 * x).min(l - 1), (2 * y).min(h - 1));
                let (x1, y1) = ((2 * x + 1).min(l - 1), (2 * y + 1).min(h - 1));
                let coins = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
                let px = |(xx, yy): (usize, usize), c: usize| sortie[debut + (yy * l + xx) * 4 + c];
                let alphas = coins.map(|p| px(p, 3));
                let somme_alpha: u32 = alphas.iter().map(|&a| u32::from(a)).sum();
                for c in 0..3 {
                    let lin = coins.map(|p| vers_lin[usize::from(px(p, c))]);
                    // Découpe alpha : un texel transparent ne donne pas sa couleur (souvent noire) au niveau.
                    let v = if decoupe.is_some() && somme_alpha > 0 {
                        lin.iter()
                            .zip(alphas)
                            .map(|(&v, a)| v * f32::from(a))
                            .sum::<f32>()
                            / somme_alpha as f32
                    } else {
                        lin.iter().sum::<f32>() / 4.0
                    };
                    niveau.push(depuis_lin(v));
                }
                // L'alpha n'est jamais en sRGB.
                niveau.push(((somme_alpha + 2) / 4) as u8);
            }
        }
        if let (Some(seuil), Some(cible)) = (decoupe, cible) {
            conserver_couverture(&mut niveau, seuil, cible);
        }
        debut = sortie.len();
        sortie.extend_from_slice(&niveau);
        (l, h) = (nl, nh);
        niveaux += 1;
    }
    Some((sortie, niveaux))
}

/// Tableau de textures (couches de même taille, RGBA 8 bits), mipmaps comprises.
pub fn tableau_textures(couches: &[&Image], srgb: bool) -> Result<Image, String> {
    let premiere = couches.first().ok_or("aucune couche")?;
    let (l, h) = (premiere.width(), premiere.height());
    let format = if srgb {
        TextureFormat::Rgba8UnormSrgb
    } else {
        TextureFormat::Rgba8Unorm
    };
    let mut donnees = Vec::new();
    let mut niveaux = 1;
    for c in couches {
        if c.width() != l || c.height() != h || c.texture_descriptor.format != format {
            return Err(format!(
                "couches de tailles ou formats différents ({}×{} {:?})",
                c.width(),
                c.height(),
                c.texture_descriptor.format
            ));
        }
        let data = c.data.as_ref().ok_or("image sans données")?;
        let (chaine, n) = mipmaps(data, l, h, srgb).ok_or("taille incohérente")?;
        if donnees.is_empty() {
            let taille = chaine
                .len()
                .checked_mul(couches.len())
                .ok_or("tableau trop grand")?;
            donnees
                .try_reserve_exact(taille)
                .map_err(|_| "mémoire insuffisante pour les textures")?;
        }
        donnees.extend_from_slice(&chaine);
        niveaux = n;
    }
    // `Image::new` vérifie la taille du seul niveau 0 : l'image est créée vide, puis reçoit la chaîne complète.
    let mut image = Image::new_uninit(
        Extent3d {
            width: l,
            height: h,
            depth_or_array_layers: couches.len() as u32,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(donnees);
    image.texture_descriptor.mip_level_count = niveaux;
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    Ok(image)
}

/// Rectangle de texels globaux couvert par l'image d'une tuile : premier texel, largeur, hauteur (un texel de marge
/// tout autour, pour l'interpolation au bord).
pub fn texels_tuile(manifeste: &Manifeste, relief: &Relief, k: (usize, usize)) -> ((i64, i64), usize, usize) {
    let a = relief.position(k.0, k.1);
    let b = relief.position((k.0 + TUILE).min(relief.nx - 1), (k.1 + TUILE).min(relief.nz - 1));
    let (ta, tb) = (peinture::texel_de(manifeste, a), peinture::texel_de(manifeste, b));
    let premier = (ta.0 - 1, ta.1 - 1);
    (
        premier,
        (tb.0 - premier.0 + 2) as usize,
        (tb.1 - premier.1 + 2) as usize,
    )
}

/// Tuiles de terrain (premier échantillon) qui touchent le bloc de peinture `k`.
pub fn tuiles_du_bloc(manifeste: &Manifeste, relief: &Relief, k: (usize, usize)) -> Vec<(usize, usize)> {
    if relief.nx < 2 || relief.nz < 2 {
        return Vec::new();
    }
    let a = peinture::position_texel(
        manifeste,
        (
            (k.0 * peinture::COTE_BLOC) as i64,
            (k.1 * peinture::COTE_BLOC) as i64,
        ),
    );
    let cote = cote_tuile(relief);
    // Une marge d'un texel : l'image d'une tuile déborde d'un texel sur ses voisines.
    let marge = peinture::RESOLUTION_M;
    let i = |v: f64, o: f64, n: usize| (((v - o) / cote).floor().max(0.0) as usize).min((n - 2) / TUILE);
    let (i0, i1) = (
        i(a[0] - marge, relief.origine[0], relief.nx),
        i(a[0] + peinture::COTE_BLOC_M + marge, relief.origine[0], relief.nx),
    );
    let (j0, j1) = (
        i(a[1] - marge, relief.origine[1], relief.nz),
        i(a[1] + peinture::COTE_BLOC_M + marge, relief.origine[1], relief.nz),
    );
    (j0..=j1)
        .flat_map(|j| (i0..=i1).map(move |i| (i * TUILE, j * TUILE)))
        .collect()
}

/// Image de peinture d'une tuile (format `Rg8Unorm` : code de surface, couverture).
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePeinture {
    /// Texels, ligne par ligne.
    pub texels: Vec<[u8; 2]>,
    /// Largeur (texels).
    pub largeur: usize,
    /// Hauteur (texels).
    pub hauteur: usize,
    /// Uniforme `UniformesSol::peinture` : coin du premier texel (m), texels par mètre, 1 si active.
    pub placement: Vec4,
    /// La tuile porte de la peinture. Sinon : image vide de 1 × 1, placement nul.
    pub peint: bool,
}

/// Image de peinture de la tuile `k` (premier échantillon). Sans peinture : image vide de 1 × 1 (une tuile qui n'a
/// que des routes garde un matériau valide sans coût).
pub fn image_peinture(
    peinture: &Peinture,
    manifeste: &Manifeste,
    relief: &Relief,
    k: (usize, usize),
) -> ImagePeinture {
    let (premier, l, h) = texels_tuile(manifeste, relief, k);
    let mut texels = vec![[0u8; 2]; l * h];
    peinture.remplir(premier, l, h, &mut texels);
    if !texels.iter().any(|t| t[1] != 0) {
        return ImagePeinture {
            texels: vec![[0, 0]],
            largeur: 1,
            hauteur: 1,
            placement: Vec4::ZERO,
            peint: false,
        };
    }
    let coin = peinture::position_texel(manifeste, premier);
    ImagePeinture {
        texels,
        largeur: l,
        hauteur: h,
        placement: Vec4::new(
            coin[0] as f32,
            coin[1] as f32,
            (1.0 / peinture::RESOLUTION_M) as f32,
            1.0,
        ),
        peint: true,
    }
}

impl ImagePeinture {
    /// Image GPU (`Rg8Unorm`).
    pub fn image(&self) -> Image {
        Image::new(
            Extent3d {
                width: self.largeur as u32,
                height: self.hauteur as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.texels.as_flattened().to_vec(),
            TextureFormat::Rg8Unorm,
            RenderAssetUsages::default(),
        )
    }
}

/// Uniforme `marin` du matériau du terrain : niveau de la mer, présence de mer, intensité des reflets, fond marin
/// autorisé (le terrain : oui).
pub fn marin(niveau_eau: Option<f64>) -> Vec4 {
    Vec4::new(
        niveau_eau.unwrap_or(-100_000.0) as f32,
        f32::from(niveau_eau.is_some()),
        0.5,
        1.0,
    )
}

// --- Plugin du jeu

/// Réglages du revêtement dans le jeu.
#[derive(Resource, Debug, Clone)]
pub struct ReglagesRevetement {
    /// Dossier des textures de revêtement dans les assets de l'hôte : `<dossier>/<clé>/{diff,nor_gl,arm}.png`, une
    /// clé par `Surface` (`bitume`, `gravier`…). L'éditeur les porte dans `assets/textures/sol`.
    pub dossier_textures: String,
    /// Portée du dessin routier depuis la caméra (m, 0 : sans limite).
    pub distance_routes_m: f32,
    /// Porosité et réception des flaques du terrain nu (les valeurs de l'herbe de l'éditeur).
    pub porosite_terrain: f32,
    /// Voir [`ReglagesRevetement::porosite_terrain`].
    pub flaques_terrain: f32,
}

impl Default for ReglagesRevetement {
    fn default() -> Self {
        Self {
            dossier_textures: "textures/sol".into(),
            distance_routes_m: DISTANCE_ROUTES_M,
            porosite_terrain: 0.9,
            flaques_terrain: 0.7,
        }
    }
}

/// État du revêtement du jeu (diagnostic : nombre de tuiles, octets envoyés au GPU).
#[derive(Resource, Default)]
pub struct RevetementJeu {
    /// Images sources en cours de chargement : `[couleur, normale, arm]` par surface.
    sources: Vec<[Handle<Image>; 3]>,
    /// Tableaux assemblés `[couleur, normale, arm]`.
    tableaux: Option<[Handle<Image>; 3]>,
    /// Révision du monde dont les tuiles sont faites.
    revision: Option<u64>,
    /// Génération : croît à chaque nouveau monde.
    generation: u64,
    tuiles: HashMap<(usize, usize), TuileRevetement>,
    /// Matériau météo du terrain nu, par matériau d'origine.
    bases: HashMap<AssetId<StandardMaterial>, Handle<MateriauMeteo>>,
    /// Octets des images de peinture et des tampons des routes.
    octets: usize,
    /// Erreurs de construction (tuile trop dense), déjà journalisées.
    erreurs: Vec<String>,
}

impl RevetementJeu {
    /// Nombre de tuiles avec routes ou peinture.
    pub fn nb_tuiles(&self) -> usize {
        self.tuiles.len()
    }

    /// Octets des images de peinture et des tampons des routes (mémoire GPU de ce module, hors textures).
    pub fn octets(&self) -> usize {
        self.octets
    }

    /// Les tableaux de textures sont prêts.
    pub fn pret(&self) -> bool {
        self.tableaux.is_some()
    }

    /// Erreurs de construction du dernier monde.
    pub fn erreurs(&self) -> &[String] {
        &self.erreurs
    }
}

struct TuileRevetement {
    image: Handle<Image>,
    placement: Vec4,
    routes: Handle<ShaderBuffer>,
    routes_zone: Vec4,
    /// Matériau par matériau d'origine.
    materiaux: HashMap<AssetId<StandardMaterial>, Handle<MateriauMeteo>>,
}

/// Morceau de terrain revêtu : génération posée et matériau d'origine.
#[derive(Component, Debug, Clone)]
pub struct RevetementPose {
    generation: u64,
    base: Handle<StandardMaterial>,
}

/// Revêtement du terrain du jeu, lu dans [`MondeCharge`]. L'hôte ajoute aussi `mcf_meteo::McfMeteoPlugin` et
/// `mcf_meteo::McfMateriauMeteoPlugin` (le matériau du terrain est le matériau météo, comme dans l'éditeur) et
/// [`super::McfTerrainPlugin`]`<MondeCharge>`. Les morceaux de terrain passent au matériau météo dès qu'ils
/// apparaissent (même image).
pub struct McfRevetementPlugin;

impl Plugin for McfRevetementPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ReglagesRevetement>()
            .init_resource::<RevetementJeu>()
            .add_systems(
                Update,
                (charger, assembler, construire, poser, rafraichir_bases, reglages)
                    .chain()
                    .after(TerrainSet),
            );
    }
}

fn charger(assets: Res<AssetServer>, reglages: Res<ReglagesRevetement>, mut etat: ResMut<RevetementJeu>) {
    if !etat.sources.is_empty() || etat.tableaux.is_some() {
        return;
    }
    let image = |chemin: String, srgb: bool| -> Handle<Image> {
        assets
            .load_builder()
            .with_settings(move |s: &mut ImageLoaderSettings| {
                s.is_srgb = srgb;
                // Gardées en mémoire principale : elles sont recopiées dans les tableaux.
                s.asset_usage = RenderAssetUsages::MAIN_WORLD;
            })
            .load(chemin)
    };
    etat.sources = Surface::TOUTES
        .iter()
        .map(|s| {
            let d = format!("{}/{}", reglages.dossier_textures, s.cle());
            [
                image(format!("{d}/diff.png"), true),
                image(format!("{d}/nor_gl.png"), false),
                image(format!("{d}/arm.png"), false),
            ]
        })
        .collect();
}

fn assembler(mut etat: ResMut<RevetementJeu>, mut images: ResMut<Assets<Image>>) {
    if etat.tableaux.is_some() || etat.sources.is_empty() {
        return;
    }
    if etat.sources.iter().flatten().any(|h| images.get(h).is_none()) {
        return;
    }
    let mut tableaux = Vec::new();
    for carte in 0..3 {
        let couches: Vec<&Image> = etat
            .sources
            .iter()
            .filter_map(|s| images.get(&s[carte]))
            .collect();
        match tableau_textures(&couches, carte == 0) {
            Ok(t) => tableaux.push(images.add(t)),
            Err(e) => {
                error!("revêtement : textures refusées ({e}), routes et peinture non affichées");
                etat.sources.clear();
                return;
            }
        }
    }
    etat.sources.clear();
    etat.tableaux = tableaux.try_into().ok();
}

/// Fait toutes les tuiles du monde chargé (une fois par monde).
fn construire(
    monde: Option<Res<MondeCharge>>,
    mut etat: ResMut<RevetementJeu>,
    mut images: ResMut<Assets<Image>>,
    mut tampons: ResMut<Assets<ShaderBuffer>>,
) {
    let Some(monde) = monde else {
        return;
    };
    let m = &monde.0;
    if etat.revision == Some(m.revision()) {
        return;
    }
    let relief = m.terrain();
    let manifeste = m.manifeste();
    let routes = routes_par_tuile(m.dessin_routes(), relief);
    let mut cles: HashSet<(usize, usize)> = routes.keys().copied().collect();
    for (b, _) in m.peinture().blocs() {
        cles.extend(tuiles_du_bloc(manifeste, relief, *b));
    }
    let cote = cote_tuile(relief);
    let mut tuiles = HashMap::new();
    let mut octets = 0;
    let mut erreurs = Vec::new();
    for k in cles {
        let im = image_peinture(m.peinture(), manifeste, relief, k);
        let ids = routes.get(&k);
        if !im.peint && ids.is_none() {
            continue;
        }
        let (routes, routes_zone) = match ids {
            Some(ids) => {
                let coin = coin_tuile(relief, k);
                match tampon_routes(m.dessin_routes(), ids, coin, cote) {
                    Ok(data) => {
                        octets += data.len() * 16;
                        (tampons.add(ShaderBuffer::from(data)), zone_routes(coin, cote))
                    }
                    Err(e) => {
                        let e = format!("tuile {k:?} : {e}");
                        error!("revêtement : {e}");
                        erreurs.push(e);
                        (Handle::default(), Vec4::ZERO)
                    }
                }
            }
            None => (Handle::default(), Vec4::ZERO),
        };
        octets += im.texels.len() * 2;
        tuiles.insert(
            k,
            TuileRevetement {
                image: images.add(im.image()),
                placement: im.placement,
                routes,
                routes_zone,
                materiaux: HashMap::new(),
            },
        );
    }
    etat.tuiles = tuiles;
    etat.bases.clear();
    etat.octets = octets;
    etat.erreurs = erreurs;
    etat.revision = Some(m.revision());
    etat.generation += 1;
}

/// Matériau météo du terrain nu pour le matériau d'origine `base`.
fn materiau_terrain(
    base: &StandardMaterial,
    reglages: &ReglagesRevetement,
    niveau_eau: Option<f64>,
) -> MateriauMeteo {
    let mut extension = ExtensionMeteo::default();
    extension.uniformes.porosite = reglages.porosite_terrain.clamp(0.0, 1.0);
    extension.uniformes.reception_flaques = reglages.flaques_terrain.clamp(0.0, 1.0);
    extension.marin = marin(niveau_eau);
    extension.distance_routes = reglages.distance_routes_m;
    MateriauMeteo {
        base: base.clone(),
        extension,
    }
}

/// Pose sur chaque morceau de terrain le matériau météo de sa tuile (revêtue ou nue).
#[allow(clippy::type_complexity)]
fn poser(
    mut commands: Commands,
    monde: Option<Res<MondeCharge>>,
    reglages: Res<ReglagesRevetement>,
    carte_abris: Option<Res<mcf_meteo::CarteAbris>>,
    mut etat: ResMut<RevetementJeu>,
    standards: Res<Assets<StandardMaterial>>,
    mut mats: ResMut<Assets<MateriauMeteo>>,
    morceaux: Query<(
        Entity,
        &EmpriseTerrain,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&RevetementPose>,
    )>,
) {
    let Some(monde) = monde else {
        return;
    };
    let Some([couleur, normale, arm]) = etat.tableaux.clone() else {
        return;
    };
    if etat.revision != Some(monde.0.revision()) {
        return;
    }
    let generation = etat.generation;
    let niveau_eau = monde.0.niveau_eau();
    let abris = carte_abris.map(|c| c.image.clone()).unwrap_or_default();
    for (e, emprise, standard, pose) in &morceaux {
        if pose.is_some_and(|p| p.generation == generation) {
            continue;
        }
        let base = match (pose, standard) {
            (Some(p), _) => p.base.clone(),
            (None, Some(s)) => s.0.clone(),
            (None, None) => continue,
        };
        let Some(base_std) = standards.get(&base) else {
            continue;
        };
        let etat = &mut *etat;
        let nu = etat
            .bases
            .entry(base.id())
            .or_insert_with(|| {
                let mut m = materiau_terrain(base_std, &reglages, niveau_eau);
                m.extension.carte_abris = abris.clone();
                mats.add(m)
            })
            .clone();
        let materiau = match etat.tuiles.get_mut(&(emprise.0, emprise.1)) {
            Some(t) => t
                .materiaux
                .entry(base.id())
                .or_insert_with(|| {
                    let mut m = materiau_terrain(base_std, &reglages, niveau_eau);
                    m.extension.carte_abris = abris.clone();
                    m.extension.carte_peinture = t.image.clone();
                    m.extension.sol_couleur = Some(couleur.clone());
                    m.extension.sol_normale = Some(normale.clone());
                    m.extension.sol_arm = Some(arm.clone());
                    m.extension.sol = uniformes_sol(t.placement);
                    m.extension.routes = t.routes.clone();
                    m.extension.routes_zone = t.routes_zone;
                    mats.add(m)
                })
                .clone(),
            None => nu,
        };
        commands
            .entity(e)
            .try_remove::<MeshMaterial3d<StandardMaterial>>()
            .try_insert((MeshMaterial3d(materiau), RevetementPose { generation, base }));
    }
}

/// Un matériau d'origine modifié (mipmaps calculées après chargement) : les matériaux météo qui en dérivent
/// reprennent ses réglages.
fn rafraichir_bases(
    mut evenements: MessageReader<AssetEvent<StandardMaterial>>,
    etat: Res<RevetementJeu>,
    standards: Res<Assets<StandardMaterial>>,
    mut mats: ResMut<Assets<MateriauMeteo>>,
) {
    for ev in evenements.read() {
        let AssetEvent::Modified { id } = ev else {
            continue;
        };
        let Some(base) = standards.get(*id) else {
            continue;
        };
        let derives = etat
            .bases
            .get(id)
            .into_iter()
            .chain(etat.tuiles.values().filter_map(|t| t.materiaux.get(id)));
        for h in derives {
            if let Some(mut m) = mats.get_mut(h) {
                m.base = base.clone();
            }
        }
    }
}

/// Portée du dessin routier changée par l'hôte.
fn reglages(
    reglages: Res<ReglagesRevetement>,
    etat: Res<RevetementJeu>,
    mut mats: ResMut<Assets<MateriauMeteo>>,
) {
    if !reglages.is_changed() {
        return;
    }
    let tous = etat
        .bases
        .values()
        .chain(etat.tuiles.values().flat_map(|t| t.materiaux.values()));
    for h in tous {
        if let Some(m) = mats.get(h)
            && m.extension.distance_routes != reglages.distance_routes_m
            && let Some(mut m) = mats.get_mut(h)
        {
            m.extension.distance_routes = reglages.distance_routes_m;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcf_carte::routes_peintes::TriangleRoute;

    #[test]
    fn bornes_des_marquages_locales_a_la_tuile() {
        let d = DessinRoutes {
            triangles: vec![TriangleRoute {
                points: [[5001.0, -3000.0], [5010.0, -2994.0], [5001.0, -2999.0]],
                surface: mcf_carte::routes_peintes::BLANC,
                priorite: 100,
                contours: 7,
                couleur_plan: [235; 3],
            }],
        };
        let data = tampon_routes(&d, &[0], [5000.0, -3001.0], 512.0).expect("index");
        assert_eq!(data[data[0].y as usize + 3], Vec4::new(1.0, 1.0, 10.0, 7.0));
    }

    #[test]
    fn index_et_plans_precis_loin_de_l_origine() {
        let t = TriangleRoute {
            points: [
                [1_000_000.0, 1_000_000.0],
                [1_000_512.0, 1_000_512.0],
                [1_000_512.0, 1_000_513.0],
            ],
            surface: 1,
            priorite: 10,
            contours: 7,
            couleur_plan: [10, 20, 30],
        };
        let d = DessinRoutes { triangles: vec![t] };
        let data = tampon_routes(&d, &[0], [1_000_000.0; 2], 512.0).expect("index");
        let references: f32 = data[1..=CELLULES * CELLULES].iter().map(|c| c.y).sum();
        assert!(
            references < 160.0,
            "{references} références au lieu de 1024 par simple englobant"
        );
        let debut = data[0].y as usize;
        for q in [[250.0, 250.2], [250.0, 300.0], [-10.0, 0.0], [510.0, 510.8]] {
            let gpu = data[debut..debut + 3]
                .iter()
                .all(|e| e.x * q[0] as f32 + e.y * q[1] as f32 + e.z >= -0.0001);
            assert_eq!(
                gpu,
                d.triangles[0].contient([q[0] + 1_000_000.0, q[1] + 1_000_000.0]),
                "{q:?}"
            );
        }
    }

    #[test]
    fn reservation_exacte_des_mipmaps() {
        for (l, h) in [(1, 1), (3, 7), (1, 17), (16, 2), (5, 5), (16, 16)] {
            let (chaine, _) = mipmaps(&vec![128; l * h * 4], l as u32, h as u32, false).expect("image");
            assert_eq!(Some(chaine.len()), octets_chaine(l, h));
        }
        assert_eq!(octets_chaine(usize::MAX, 2), None);
        assert!(mipmaps(&[], u32::MAX, u32::MAX, false).is_none());
    }

    #[test]
    fn chaine_complete_jusqua_un_pixel() {
        let (l, h) = (8u32, 4u32);
        let data = vec![200u8; (l * h * 4) as usize];
        let (chaine, niveaux) = mipmaps(&data, l, h, true).expect("taille cohérente");
        // 8×4, 4×2, 2×1, 1×1.
        assert_eq!(niveaux, 4);
        assert_eq!(chaine.len(), (32 + 8 + 2 + 1) * 4);
        // Une image uniforme reste uniforme (aller-retour sRGB ↔ linéaire exact à l'arrondi près).
        assert!(chaine.iter().all(|&v| v.abs_diff(200) <= 1), "{chaine:?}");
    }

    #[test]
    fn moyenne_en_lumiere_lineaire() {
        // Damier noir / blanc 2×2 : la moyenne linéaire 0,5 vaut ~188 en sRGB (et non 128).
        let n = [0, 0, 0, 255];
        let b = [255, 255, 255, 255];
        let data: Vec<u8> = [n, b, b, n].concat();
        let (chaine, _) = mipmaps(&data, 2, 2, true).expect("2×2");
        assert!((187..=189).contains(&chaine[16]), "{}", chaine[16]);
        let (chaine, _) = mipmaps(&data, 2, 2, false).expect("2×2");
        assert!((127..=128).contains(&chaine[16]), "{}", chaine[16]);
    }

    #[test]
    fn taille_incoherente_refusee() {
        assert!(mipmaps(&[0; 12], 2, 2, false).is_none());
    }

    /// 4 × 4, quatre blocs 2 × 2 : 4, 2, 1 et 0 texels opaques (7 / 16 au-dessus du seuil).
    fn feuillage_4x4() -> Vec<u8> {
        let opaque = |x: usize, y: usize| match (x / 2, y / 2) {
            (0, 0) => true,
            (1, 0) => y.is_multiple_of(2),
            (0, 1) => x.is_multiple_of(2) && y.is_multiple_of(2),
            _ => false,
        };
        let mut data = Vec::new();
        for y in 0..4 {
            for x in 0..4 {
                if opaque(x, y) {
                    data.extend_from_slice(&[40, 160, 20, 255]);
                } else {
                    data.extend_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        data
    }

    #[test]
    fn decoupe_garde_la_couverture_du_niveau_0() {
        let data = feuillage_4x4();
        assert_eq!(couverture(&data, 0.6), 7.0 / 16.0);
        // Niveau 1 = 2 × 2 texels, après les 16 du niveau 0. Alphas moyens : 255, 128, 64, 0.
        let niveau_1 = |chaine: &[u8]| chaine[16 * 4..20 * 4].to_vec();
        let (simple, _) = mipmaps(&data, 4, 4, true).expect("4×4");
        assert_eq!(
            couverture(&niveau_1(&simple), 0.6),
            0.25,
            "moyenne simple : la couronne se creuse"
        );
        let (decoupe, niveaux) = mipmaps_decoupe(&data, 4, 4, true, 0.6).expect("4×4");
        assert_eq!(niveaux, 3);
        assert_eq!(&decoupe[..16 * 4], &data[..], "niveau 0 inchangé");
        // Cible 0,4375 : 0,5 est la part atteignable la plus proche (0,25 plus loin).
        assert_eq!(couverture(&niveau_1(&decoupe), 0.6), 0.5);
    }

    #[test]
    fn decoupe_ne_noircit_pas_la_couleur() {
        // Un texel vert opaque, trois texels transparents noirs.
        let mut data = vec![0u8; 16];
        data[..4].copy_from_slice(&[40, 160, 20, 255]);
        let (decoupe, _) = mipmaps_decoupe(&data, 2, 2, true, 0.5).expect("2×2");
        assert_eq!(&decoupe[16..19], &[40, 160, 20], "couleur du seul texel visible");
        let (simple, _) = mipmaps(&data, 2, 2, true).expect("2×2");
        assert!(
            simple[17] < 100,
            "moyenne simple : vert assombri ({})",
            simple[17]
        );
    }

    #[test]
    fn decoupe_seuil_invalide_sans_panique() {
        let data = feuillage_4x4();
        for seuil in [0.0, -1.0, 2.0, f32::NAN] {
            let (chaine, niveaux) = mipmaps_decoupe(&data, 4, 4, true, seuil).expect("4×4");
            assert_eq!(niveaux, 3);
            assert_eq!(chaine.len(), (16 + 4 + 1) * 4);
        }
    }

    #[test]
    fn tuile_trop_dense_refusee_sans_panique() {
        // 300 000 triangles dans une tuile : plus de 16 Mio de tampon.
        let t = TriangleRoute {
            points: [[1.0, 1.0], [2.0, 1.0], [1.0, 2.0]],
            surface: 1,
            priorite: 1,
            contours: 0,
            couleur_plan: [0; 3],
        };
        let d = DessinRoutes {
            triangles: vec![t; 300_000],
        };
        let ids: Vec<usize> = (0..d.triangles.len()).collect();
        assert!(tampon_routes(&d, &ids, [0.0; 2], 512.0).is_err());
    }
}

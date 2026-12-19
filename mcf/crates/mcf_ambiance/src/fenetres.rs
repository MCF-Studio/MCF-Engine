//! Fenêtres éclairées la nuit (C-2026-12-19-E10, étape 1 de la ville de nuit, `mcf/docs/ambiance.md`).
//!
//! [`AdopterFenetres`] se pose sur la racine d'une scène chargée (glTF d'un bâtiment), comme
//! [`crate::lumieres::AdopterLumieres`]. Chaque maillage de vitre (nom de matériau selon le contrat,
//! [`est_vitre`]) reçoit une fois, au chargement, le numéro de son îlot connexe ([`ilots`]) : une fenêtre
//! fusionnée avec d'autres dans un même maillage n'est jamais coupée en deux. Un îlot plus grand que
//! [`SEUIL_MUR_RIDEAU_M`] est un mur-rideau : le shader le découpe en cellules d'étage ([`CELLULE_MUR_RIDEAU_M`]).
//!
//! Graine d'une fenêtre : position MONDE de l'origine du maillage arrondie à 10 cm, mêlée au numéro de l'îlot
//! ([`graine_ilot`]) ; cellule d'un mur-rideau : sa position monde ([`graine_cellule`]). Même placement = même
//! graine sur tous les clients, sans réseau. Le maillage reste partagé entre les instances d'un bâtiment : la
//! position vient de la transformation de l'instance, lue dans le shader.
//!
//! Part des fenêtres allumées : [`part_allumee`] (forte vers 21 h, faible vers 3 h, nulle de jour). Une fenêtre
//! est allumée si son tirage du jour est sous la part ([`fenetre_allumee`]) : quand la part baisse, les fenêtres
//! s'éteignent une par une, et ce ne sont pas les mêmes chaque nuit. Couleur de 2 700 à 6 500 K tirée de la
//! graine ([`couleur_fenetre`]). Rendu émissif seulement (le bloom fait le halo), aucune lumière ajoutée.
//!
//! Rendu (étape 2c) : une vitre adoptée passe au matériau météo (`mcf_meteo`, `UniformesSurface::vitre`), le même
//! que les autres objets : mouillée, ruisselante et givrée, puis allumée la nuit. Les fonctions de tirage sont
//! recopiées à l'identique dans `mcf_meteo/src/vitres_allumees.wesl` : toute modification se fait des deux côtés
//! (les tests ne voient que le côté Rust).

use bevy::math::Vec3;

/// Distance de soudure des sommets pour trouver les îlots (m) : deux sommets plus proches sont le même point.
pub const SOUDURE_M: f32 = 0.001;
/// Au-delà de cette taille (plus grand côté de la boîte, m), un îlot est un mur-rideau découpé en cellules.
pub const SEUIL_MUR_RIDEAU_M: f32 = 4.0;
/// Taille d'une cellule de mur-rideau (x, y, z en m) : une travée de bureau sur un étage.
pub const CELLULE_MUR_RIDEAU_M: [f32; 3] = [1.6, 3.2, 1.6];
/// Nombre maximal d'îlots numérotés par maillage : le numéro voyage en `f32` (exact jusqu'à 2²⁴).
pub const ILOTS_MAX: u32 = 1 << 24;

/// Contrat de nommage (`mcf/docs/ambiance.md` § Fenêtres) : vrai si le matériau `nom` est une vitre de
/// bâtiment. Casse ignorée, suffixe Blender `.007` ignoré. Nom conseillé pour un nouvel asset : `MCF_Fenetre`.
/// Reconnus aussi (assets existants) : un nom qui contient `fenetre`, `glass`, `vitre`, `vitrage`, `windows`, ou
/// le mot `verre` seul (pas `verre_noir`, `verre_fume` : lunettes, phares).
pub fn est_vitre(nom: &str) -> bool {
    let nom = nom.trim();
    let nom = match nom.rsplit_once('.') {
        Some((tete, suffixe)) if !suffixe.is_empty() && suffixe.bytes().all(|b| b.is_ascii_digit()) => tete,
        _ => nom,
    };
    let bas = nom.to_lowercase();
    if bas == "verre" {
        return true;
    }
    ["fenetre", "fenêtre", "glass", "vitre", "vitrage", "windows"]
        .iter()
        .any(|m| bas.contains(m))
}

/// Îlots connexes d'un maillage de vitres.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ilots {
    /// Numéro d'îlot de chaque sommet (dans `0..nombre`, ordre du premier sommet rencontré).
    pub par_sommet: Vec<u32>,
    /// Nombre d'îlots.
    pub nombre: u32,
    /// Pour chaque îlot : vrai si c'est un mur-rideau (plus grand côté de sa boîte > [`SEUIL_MUR_RIDEAU_M`]).
    pub mur_rideau: Vec<bool>,
}

fn racine(parents: &mut [u32], mut i: u32) -> u32 {
    while parents[i as usize] != i {
        let p = parents[i as usize];
        parents[i as usize] = parents[p as usize];
        i = p;
    }
    i
}

fn unir(parents: &mut [u32], a: u32, b: u32) {
    let (ra, rb) = (racine(parents, a), racine(parents, b));
    if ra != rb {
        // La plus petite racine gagne : résultat indépendant de l'ordre des triangles.
        let (petite, grande) = if ra < rb { (ra, rb) } else { (rb, ra) };
        parents[grande as usize] = petite;
    }
}

/// Découpe un maillage en îlots connexes : deux triangles qui partagent un sommet (à [`SOUDURE_M`] près) sont dans
/// le même îlot. `indices` = `None` : triangles pris dans l'ordre des sommets. Données non fiables (GLB) : un
/// triangle qui cite un sommet hors bornes est ignoré ; un sommet non fini reste seul dans son îlot.
pub fn ilots(positions: &[[f32; 3]], indices: Option<&[u32]>) -> Ilots {
    let n = positions.len();
    if n == 0 {
        return Ilots::default();
    }
    let mut parents: Vec<u32> = (0..n as u32).collect();
    // Soudure : sommets à la même position arrondie au millimètre.
    let mut soudes: std::collections::HashMap<[i64; 3], u32> = std::collections::HashMap::with_capacity(n);
    for (i, p) in positions.iter().enumerate() {
        if !p.iter().all(|v| v.is_finite()) {
            continue;
        }
        let cle = p.map(|v| (f64::from(v) / f64::from(SOUDURE_M)).round() as i64);
        match soudes.entry(cle) {
            std::collections::hash_map::Entry::Occupied(e) => unir(&mut parents, *e.get(), i as u32),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(i as u32);
            }
        }
    }
    let mut triangle = |a: u32, b: u32, c: u32| {
        if (a as usize) < n && (b as usize) < n && (c as usize) < n {
            unir(&mut parents, a, b);
            unir(&mut parents, a, c);
        }
    };
    match indices {
        Some(idx) => idx
            .as_chunks::<3>()
            .0
            .iter()
            .for_each(|&[a, b, c]| triangle(a, b, c)),
        None => (0..(n / 3) as u32).for_each(|t| triangle(3 * t, 3 * t + 1, 3 * t + 2)),
    }
    // Numérotation compacte dans l'ordre du premier sommet ; boîte de chaque îlot.
    let mut numero = vec![u32::MAX; n];
    let mut par_sommet = Vec::with_capacity(n);
    let mut boites: Vec<([f32; 3], [f32; 3])> = Vec::new();
    for (i, p) in positions.iter().enumerate() {
        let r = racine(&mut parents, i as u32) as usize;
        if numero[r] == u32::MAX {
            numero[r] = boites.len() as u32;
            boites.push(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]));
        }
        let k = numero[r];
        par_sommet.push(k);
        if p.iter().all(|v| v.is_finite()) {
            let b = &mut boites[k as usize];
            for (a, &v) in p.iter().enumerate() {
                b.0[a] = b.0[a].min(v);
                b.1[a] = b.1[a].max(v);
            }
        }
    }
    let mur_rideau = boites
        .iter()
        .map(|(min, max)| (0..3).any(|a| max[a] - min[a] > SEUIL_MUR_RIDEAU_M))
        .collect();
    Ilots {
        par_sommet,
        nombre: boites.len() as u32,
        mur_rideau,
    }
}

/// Mélangeur 32 bits (PCG) : le même dans `vitres_allumees.wesl` (u32 sur GPU, pas de 64 bits).
pub fn melange32(x: u32) -> u32 {
    let etat = x.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let mot = ((etat >> ((etat >> 28) + 4)) ^ etat).wrapping_mul(277_803_737);
    (mot >> 22) ^ mot
}

/// Clé d'une position monde arrondie à 10 cm, demi vers le haut (même calcul que `cle_position` dans `vitres_allumees.wesl`).
pub fn cle_position(p: Vec3) -> u32 {
    let q = |v: f32| {
        if v.is_finite() {
            (v * 10.0 + 0.5).floor() as i32 as u32
        } else {
            0
        }
    };
    melange32(q(p.x) ^ melange32(q(p.y) ^ melange32(q(p.z))))
}

/// Graine d'une fenêtre : îlot `ilot` d'un maillage dont l'origine est à `origine_monde`.
pub fn graine_ilot(origine_monde: Vec3, ilot: u32) -> u32 {
    melange32(cle_position(origine_monde) ^ melange32(ilot))
}

/// Cellule de mur-rideau qui contient le point `p` (monde), en coordonnées entières.
pub fn cellule_mur_rideau(p: Vec3) -> [i32; 3] {
    let c = CELLULE_MUR_RIDEAU_M;
    let f = |v: f32, t: f32| if v.is_finite() { (v / t).floor() as i32 } else { 0 };
    [f(p.x, c[0]), f(p.y, c[1]), f(p.z, c[2])]
}

/// Graine de la cellule de mur-rideau qui contient le point `p` (monde).
pub fn graine_cellule(p: Vec3) -> u32 {
    let [x, y, z] = cellule_mur_rideau(p);
    melange32(x as u32 ^ melange32(y as u32 ^ melange32(z as u32 ^ 0x5bd1_e995)))
}

/// Tirage dans [0, 1) d'une graine pour le jour `jour` : change chaque jour.
pub fn tirage_du_jour(graine: u32, jour: u32) -> f32 {
    (melange32(graine ^ melange32(jour)) >> 8) as f32 / (1u32 << 24) as f32
}

/// Vrai si la fenêtre de graine `graine` est allumée le jour `jour` quand la part allumée est `part`.
pub fn fenetre_allumee(graine: u32, jour: u32, part: f32) -> bool {
    part.is_finite() && tirage_du_jour(graine, jour) < part
}

/// Part des fenêtres allumées selon l'heure de la nuit (avant le facteur d'obscurité) : `(heure, part)`.
/// Soirée forte (≈ 35 % à 21 h), creux vers 4 h (≈ 5 %), réveil vers 6-7 h (retour de Boss sur la planche du
/// 2026-12-19 : 62 % à 21 h donnait des immeubles pleins de lumière).
const PROFIL_HEURE: [(f32, f32); 13] = [
    (0.0, 0.18),
    (2.0, 0.09),
    (3.0, 0.06),
    (4.0, 0.05),
    (5.0, 0.06),
    (6.5, 0.14),
    (7.5, 0.18),
    (9.0, 0.10),
    (17.0, 0.12),
    (19.0, 0.26),
    (21.0, 0.35),
    (23.0, 0.26),
    (24.0, 0.18),
];

/// Hauteur du soleil (degrés) au-dessus de laquelle aucune fenêtre n'est allumée.
pub const SOLEIL_JOUR_DEG: f32 = 4.0;
/// Hauteur du soleil (degrés) sous laquelle la part est pleine.
pub const SOLEIL_NUIT_DEG: f32 = -6.0;

/// Part des fenêtres allumées (dans [0, 1]) à l'`heure` locale (h, [0, 24)) avec le soleil à
/// `hauteur_soleil_deg`. Nulle de jour ; entre [`SOLEIL_JOUR_DEG`] et [`SOLEIL_NUIT_DEG`], elle monte avec
/// l'obscurité. Entrée non finie → 0 (rien d'allumé plutôt qu'une ville entière).
pub fn part_allumee(heure: f32, hauteur_soleil_deg: f32) -> f32 {
    if !heure.is_finite() || !hauteur_soleil_deg.is_finite() {
        return 0.0;
    }
    let h = heure.rem_euclid(24.0);
    let mut profil = PROFIL_HEURE[0].1;
    for paire in PROFIL_HEURE.windows(2) {
        let ((h0, p0), (h1, p1)) = (paire[0], paire[1]);
        if (h0..=h1).contains(&h) {
            profil = p0 + (p1 - p0) * (h - h0) / (h1 - h0);
            break;
        }
    }
    let obscurite =
        ((SOLEIL_JOUR_DEG - hauteur_soleil_deg) / (SOLEIL_JOUR_DEG - SOLEIL_NUIT_DEG)).clamp(0.0, 1.0);
    (profil * obscurite).clamp(0.0, 1.0)
}

/// Couleurs linéaires (2 700 K, 3 500 K, 4 000 K, 6 500 K), les mêmes dans `vitres_allumees.wesl`. Plus saturées que le
/// corps noir : vues de loin à travers une vitre, les lampes d'intérieur paraissent orangées.
pub const COULEURS_K: [[f32; 3]; 4] = [
    [1.0, 0.40, 0.10],
    [1.0, 0.55, 0.22],
    [1.0, 0.66, 0.38],
    [0.82, 0.90, 1.0],
];

/// Part des fenêtres froides (4 000 à 6 500 K : écran, néon de bureau).
pub const PART_FROIDES: f32 = 0.12;

/// Couleur (linéaire, composante max = 1) et force relative (dans [0,3 ; 1]) d'une fenêtre : chaude (2 700 à
/// 3 500 K) le plus souvent, froide (4 000 à 6 500 K) pour [`PART_FROIDES`] des fenêtres.
pub fn couleur_fenetre(graine: u32) -> ([f32; 3], f32) {
    let u = (melange32(graine ^ 0x68e3_1da4) >> 8) as f32 / (1u32 << 24) as f32;
    let f = (melange32(graine ^ 0xb529_7a4d) >> 8) as f32 / (1u32 << 24) as f32;
    let (a, b, m) = if u < 1.0 - PART_FROIDES {
        (0, 1, u / (1.0 - PART_FROIDES))
    } else {
        (2, 3, (u - (1.0 - PART_FROIDES)) / PART_FROIDES)
    };
    let c = core::array::from_fn(|i| COULEURS_K[a][i] + (COULEURS_K[b][i] - COULEURS_K[a][i]) * m);
    (c, 0.3 + 0.7 * f)
}

/// Hauteur d'un étage pour le dégradé dans la fenêtre (m) : le bas de l'étage est plus sombre.
pub const ETAGE_M: f32 = 3.2;
/// Largeur du motif de rideau (m).
pub const RIDEAU_M: f32 = 1.3;
/// Part des fenêtres avec un rideau partiel.
pub const PART_RIDEAUX: f32 = 0.35;

fn lisse(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Profondeur dans une fenêtre (même calcul que `profondeur` dans `vitres_allumees.wesl`) : facteur dans [0,13 ; 1] au
/// point de hauteur monde `y` et d'abscisse `s` le long de la façade (m). Le bas de l'étage est plus sombre (le
/// plafonnier éclaire le haut de la pièce) ; une fenêtre sur trois a un rideau tiré d'un côté.
pub fn profondeur(y: f32, s: f32, graine: u32) -> f32 {
    if !y.is_finite() || !s.is_finite() {
        return 1.0;
    }
    let v = (y / ETAGE_M).rem_euclid(1.0);
    let mut f = 0.45 + 0.55 * lisse(0.05, 0.75, v);
    let r = melange32(graine ^ 0x1b87_3593);
    if ((r >> 8) as f32 / (1u32 << 24) as f32) < PART_RIDEAUX {
        let x = (s / RIDEAU_M).rem_euclid(1.0);
        let x = if r & 1 == 1 { x } else { 1.0 - x };
        let bord = 0.3 + 0.4 * ((melange32(r) >> 8) as f32 / (1u32 << 24) as f32);
        f *= 0.3 + 0.7 * lisse(bord - 0.08, bord + 0.08, x);
    }
    f
}

/// Encodage de l'îlot dans la deuxième coordonnée de texture (`ATTRIBUTE_UV_1`) : `(numéro, 1 si mur-rideau)`.
/// Le numéro est borné à [`ILOTS_MAX`] − 1 (exact en `f32`).
pub fn uv_ilot(ilots: &Ilots, sommet: usize) -> [f32; 2] {
    let k = ilots.par_sommet[sommet];
    let grand = ilots.mur_rideau[k as usize];
    [k.min(ILOTS_MAX - 1) as f32, if grand { 1.0 } else { 0.0 }]
}

/// Luminance d'essai lue dans un texte (`MCF_FENETRES_LUMINANCE`) : nombre fini dans [0, 1000], sinon `None`.
pub fn luminance_essai(texte: &str) -> Option<f32> {
    texte
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|l| l.is_finite() && (0.0..=1000.0).contains(l))
}

#[cfg(feature = "rendu")]
pub use rendu::{AdopterFenetres, ReglagesFenetres, VitreAdoptee};

#[cfg(feature = "rendu")]
pub(crate) fn construire(app: &mut bevy::app::App) {
    rendu::construire(app);
}

#[cfg(feature = "rendu")]
mod rendu {
    use super::*;
    use bevy::asset::AssetId;
    use bevy::gltf::GltfMaterialName;
    use bevy::mesh::{Indices, VertexAttributeValues};
    use bevy::platform::collections::{HashMap, HashSet};
    use bevy::prelude::*;
    use mcf_meteo::CarteAbris;
    use mcf_meteo::materiau_meteo::{MateriauMeteo, materiau_objet};

    /// Racine d'une scène dont les vitres s'allument la nuit (bâtiment). Les vitres arrivées sous elle (nom de
    /// matériau selon [`est_vitre`]) passent au matériau météo de vitre (`mcf_meteo`, `UniformesSurface::vitre`) :
    /// mouillée, ruisselante et givrée comme les autres objets, puis allumée la nuit.
    #[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
    pub struct AdopterFenetres;

    /// Marque une vitre adoptée (matériau remplacé, îlots écrits).
    #[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct VitreAdoptee;

    /// Réglages des fenêtres de nuit.
    #[derive(Resource, Debug, Clone, PartialEq)]
    pub struct ReglagesFenetres {
        /// Luminance d'une fenêtre allumée (multiplie la couleur émissive, mêmes unités que
        /// `StandardMaterial::emissive`).
        pub luminance: f32,
        /// Écart minimal de part pour réécrire les matériaux : moins d'écritures, même rendu à l'œil.
        pub pas_part: f32,
        /// Faux : aucune vitre adoptée (mesure « avant » sur le même exe).
        pub actif: bool,
    }

    impl ReglagesFenetres {
        /// Réglages par défaut, puis variables d'essai (PC de développement, mesures) : `MCF_FENETRES=0` coupe
        /// l'adoption ; `MCF_FENETRES_LUMINANCE` remplace la luminance (voir [`luminance_essai`]). Une valeur
        /// refusée est ignorée (avertissement).
        pub fn depuis_env() -> Self {
            let mut r = Self::default();
            if std::env::var("MCF_FENETRES").is_ok_and(|v| v.trim() == "0") {
                r.actif = false;
            }
            if let Ok(v) = std::env::var("MCF_FENETRES_LUMINANCE") {
                match luminance_essai(&v) {
                    Some(l) => r.luminance = l,
                    None => warn!("MCF_FENETRES_LUMINANCE refusée (nombre fini dans [0, 1000] attendu)"),
                }
            }
            r
        }
    }

    impl Default for ReglagesFenetres {
        fn default() -> Self {
            Self {
                luminance: 3.0,
                pas_part: 0.005,
                actif: true,
            }
        }
    }

    /// Matériau d'origine d'une vitre : celui du glTF, ou sa version météo si la météo l'a pris avant.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum Origine {
        Standard(AssetId<StandardMaterial>),
        Meteo(AssetId<MateriauMeteo>),
    }

    /// Correspondances déjà faites : matériau d'origine → matériau météo de vitre ; maillages déjà découpés.
    #[derive(Resource, Default)]
    struct CacheVitres {
        materiaux: HashMap<Origine, Handle<MateriauMeteo>>,
        maillages: HashSet<AssetId<Mesh>>,
        /// Dernier état écrit dans les matériaux.
        ecrit: Option<Vec4>,
    }

    pub(super) fn construire(app: &mut App) {
        app.insert_resource(ReglagesFenetres::depuis_env())
            .init_resource::<CacheVitres>()
            .init_resource::<crate::cycle::ReglagesCycle>()
            // `PreUpdate` : avant la conversion des objets au matériau météo (`mcf_meteo`, `Update`). Une vitre que
            // la météo a prise avant (scène posée plus tard dans l'image) est adoptée quand même, depuis sa version
            // météo. Jamais deux matériaux sur la même entité.
            .add_systems(PreUpdate, adopter_fenetres)
            .add_systems(Update, (rafraichir_vitres, allumer_fenetres).chain());
    }

    /// Résultat du découpage d'un maillage de vitre.
    enum Decoupe {
        /// Îlots écrits (ou déjà écrits).
        Fait,
        /// Maillage pas encore chargé : réessayer à l'image suivante.
        Attente,
        /// Maillage illisible (données déjà parties au GPU, pas de positions) : la vitre reste telle quelle.
        Impossible,
    }

    /// Écrit les îlots dans le maillage (une fois par maillage).
    fn decouper(maillages: &mut Assets<Mesh>, id: AssetId<Mesh>, cache: &mut CacheVitres) -> Decoupe {
        if cache.maillages.contains(&id) {
            return Decoupe::Fait;
        }
        let Some(mut maillage) = maillages.get_mut(id) else {
            return Decoupe::Attente;
        };
        let Ok(Some(VertexAttributeValues::Float32x3(positions))) =
            maillage.try_attribute_option(Mesh::ATTRIBUTE_POSITION)
        else {
            return Decoupe::Impossible;
        };
        let positions = positions.clone();
        let indices: Option<Vec<u32>> = match maillage.try_indices_option() {
            Ok(i) => i.map(|i| match i {
                Indices::U16(v) => v.iter().map(|&x| u32::from(x)).collect(),
                Indices::U32(v) => v.clone(),
            }),
            Err(_) => return Decoupe::Impossible,
        };
        let decoupe = ilots(&positions, indices.as_deref());
        let uv: Vec<[f32; 2]> = (0..positions.len()).map(|s| uv_ilot(&decoupe, s)).collect();
        if maillage.try_insert_attribute(Mesh::ATTRIBUTE_UV_1, uv).is_err() {
            return Decoupe::Impossible;
        }
        cache.maillages.insert(id);
        Decoupe::Fait
    }

    /// Matériau météo d'une vitre, d'après sa base : verre (porosité 0), givre reçu, pas de flaques, allumage
    /// `etat` (`w` = 1 : vitre).
    fn materiau_vitre(base: StandardMaterial, carte: Option<&CarteAbris>, etat: Vec4) -> MateriauMeteo {
        let mut m = materiau_objet(base, carte);
        m.extension.uniformes.porosite = 0.0;
        m.extension.uniformes.vitre = etat_vitre(etat);
        m
    }

    /// État écrit dans l'uniforme `vitre` : part, jour, luminance, et 1 (vitre).
    fn etat_vitre(etat: Vec4) -> Vec4 {
        Vec4::new(etat.x, etat.y, etat.z, 1.0)
    }

    /// Remplace le matériau des vitres arrivées sous une racine [`AdopterFenetres`]. Seules les entités nouvelles
    /// (et celles en attente de chargement) sont examinées : rien n'est parcouru au repos. Sans
    /// `McfMateriauMeteoPlugin` (pas de `Assets<MateriauMeteo>`) : aucune vitre adoptée, un avertissement.
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn adopter_fenetres(
        mut commandes: Commands,
        arrivees: Query<Entity, Added<GltfMaterialName>>,
        candidates: Query<
            (
                Option<&MeshMaterial3d<StandardMaterial>>,
                Option<&MeshMaterial3d<MateriauMeteo>>,
                &Mesh3d,
                &GltfMaterialName,
            ),
            Without<VitreAdoptee>,
        >,
        parents: Query<&ChildOf>,
        racines: Query<(), With<AdopterFenetres>>,
        standards: Res<Assets<StandardMaterial>>,
        materiaux_meteo: Option<ResMut<Assets<MateriauMeteo>>>,
        carte: Option<Res<CarteAbris>>,
        mut maillages: ResMut<Assets<Mesh>>,
        mut cache: ResMut<CacheVitres>,
        mut en_attente: Local<Vec<Entity>>,
        reglages: Res<ReglagesFenetres>,
    ) {
        if !reglages.actif {
            return;
        }
        let Some(mut materiaux_meteo) = materiaux_meteo else {
            if !arrivees.is_empty() {
                warn_once!("fenêtres : McfMateriauMeteoPlugin absent, vitres laissées éteintes");
            }
            return;
        };
        let entites: Vec<Entity> = en_attente.drain(..).chain(arrivees.iter()).collect();
        for entite in entites {
            let Ok((standard, meteo, maillage, nom)) = candidates.get(entite) else {
                continue;
            };
            if !est_vitre(&nom.0) || !parents.iter_ancestors(entite).any(|e| racines.contains(e)) {
                continue;
            }
            // Base du matériau d'origine ; `None` : pas encore chargé.
            let (origine, base) = match (standard, meteo) {
                (Some(s), _) => (Origine::Standard(s.0.id()), standards.get(&s.0).cloned()),
                (None, Some(m)) => {
                    let existant = materiaux_meteo.get(&m.0);
                    // Déjà une vitre (copie d'un LOD, par exemple) : rien à remplacer.
                    if existant.is_some_and(|e| e.extension.uniformes.vitre.w > 0.5) {
                        commandes.entity(entite).try_insert(VitreAdoptee);
                        continue;
                    }
                    (Origine::Meteo(m.0.id()), existant.map(|e| e.base.clone()))
                }
                (None, None) => continue,
            };
            let Some(base) = base else {
                en_attente.push(entite);
                continue;
            };
            match decouper(&mut maillages, maillage.0.id(), &mut cache) {
                Decoupe::Fait => {}
                Decoupe::Attente => {
                    en_attente.push(entite);
                    continue;
                }
                Decoupe::Impossible => {
                    warn_once!(
                        "fenêtres : maillage de vitre illisible (données parties au GPU), vitre laissée éteinte"
                    );
                    continue;
                }
            }
            let etat = cache.ecrit.unwrap_or(Vec4::ZERO);
            let vitre = cache
                .materiaux
                .entry(origine)
                .or_insert_with(|| materiaux_meteo.add(materiau_vitre(base, carte.as_deref(), etat)))
                .clone();
            let mut e = commandes.entity(entite);
            match origine {
                Origine::Standard(_) => e.try_remove::<MeshMaterial3d<StandardMaterial>>(),
                Origine::Meteo(_) => e.try_remove::<MeshMaterial3d<MateriauMeteo>>(),
            };
            e.try_insert((MeshMaterial3d(vitre), VitreAdoptee));
        }
    }

    /// Un matériau d'origine modifié après l'adoption (mipmaps, textures relâchées par l'éditeur) : sa version
    /// vitre reprend ses réglages.
    fn rafraichir_vitres(
        mut evenements: MessageReader<AssetEvent<StandardMaterial>>,
        cache: Res<CacheVitres>,
        standards: Res<Assets<StandardMaterial>>,
        materiaux_meteo: Option<ResMut<Assets<MateriauMeteo>>>,
    ) {
        let Some(mut materiaux_meteo) = materiaux_meteo else {
            return;
        };
        for ev in evenements.read() {
            if let AssetEvent::Modified { id } = ev
                && let Some(h) = cache.materiaux.get(&Origine::Standard(*id))
                && let Some(base) = standards.get(*id)
                && let Some(mut m) = materiaux_meteo.get_mut(h)
            {
                m.base = base.clone();
            }
        }
    }

    /// Met la part allumée dans les matériaux de vitre, seulement quand elle change assez.
    fn allumer_fenetres(
        heure: Option<Res<crate::cycle::HeureDuMonde>>,
        cycle: Res<crate::cycle::ReglagesCycle>,
        reglages: Res<ReglagesFenetres>,
        mut cache: ResMut<CacheVitres>,
        materiaux_meteo: Option<ResMut<Assets<MateriauMeteo>>>,
    ) {
        let Some(mut materiaux_meteo) = materiaux_meteo else {
            return;
        };
        if cache.materiaux.is_empty() {
            return;
        }
        // Sans heure du monde : scène à lumière fixe, fenêtres éteintes.
        let (part, jour) = heure.map_or((0.0, 0), |h| {
            let h = (*h).normalisee();
            let astres = crate::cycle::calculer(&h, &cycle);
            (part_allumee(h.heure, astres.soleil.hauteur_deg), h.jour)
        });
        let luminance = if reglages.luminance.is_finite() {
            reglages.luminance.max(0.0)
        } else {
            0.0
        };
        let voulu = Vec4::new(part, (jour % ILOTS_MAX) as f32, luminance, 0.0);
        if let Some(ecrit) = cache.ecrit
            && (ecrit.x - voulu.x).abs() < reglages.pas_part.max(0.0)
            && ecrit.yzw() == voulu.yzw()
            && !(voulu.x == 0.0 && ecrit.x != 0.0)
        {
            return;
        }
        cache.ecrit = Some(voulu);
        for vitre in cache.materiaux.values() {
            if let Some(mut m) = materiaux_meteo.get_mut(vitre) {
                m.extension.uniformes.vitre = etat_vitre(voulu);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Quad (2 triangles) dans le plan XY, coin `(x, y, z)`, taille `l × h`.
    fn quad(pos: &mut Vec<[f32; 3]>, idx: &mut Vec<u32>, x: f32, y: f32, z: f32, l: f32, h: f32) {
        let b = pos.len() as u32;
        pos.extend([[x, y, z], [x + l, y, z], [x + l, y + h, z], [x, y + h, z]]);
        idx.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
    }

    #[test]
    fn contrat_de_nommage() {
        for oui in [
            "MCF_Fenetre",
            "M_Glass",
            "MI_Glass",
            "M_Cite_Windows",
            "verre",
            "BANK_Vitrage.007",
            "vitre_bureau",
        ] {
            assert!(est_vitre(oui), "{oui}");
        }
        for non in [
            "M_ATMPanel",
            "M_NoisePanel",
            "verre_noir",
            "verre_fume",
            "M_Window_Frame",
            "Brique",
            "",
        ] {
            assert!(!est_vitre(non), "{non}");
        }
    }

    #[test]
    fn deux_fenetres_separees_font_deux_ilots() {
        let (mut p, mut i) = (Vec::new(), Vec::new());
        quad(&mut p, &mut i, 0.0, 0.0, 0.0, 1.2, 1.5);
        quad(&mut p, &mut i, 2.0, 0.0, 0.0, 1.2, 1.5);
        let r = ilots(&p, Some(&i));
        assert_eq!(r.nombre, 2);
        assert_eq!(&r.par_sommet[..4], &[0; 4]);
        assert_eq!(&r.par_sommet[4..], &[1; 4]);
        assert_eq!(r.mur_rideau, vec![false, false]);
    }

    #[test]
    fn sommets_doubles_soudes_au_millimetre() {
        // Deux quads qui se touchent par une arête, sommets dupliqués (normales séparées) à 0,2 mm près.
        let (mut p, mut i) = (Vec::new(), Vec::new());
        quad(&mut p, &mut i, 0.0, 0.0, 0.0, 1.0, 1.5);
        quad(&mut p, &mut i, 1.0002, 0.0, 0.0, 1.0, 1.5);
        let r = ilots(&p, Some(&i));
        assert_eq!(r.nombre, 1, "une fenêtre à deux battants reste une seule fenêtre");
        // À 5 mm : deux fenêtres.
        let (mut p, mut i) = (Vec::new(), Vec::new());
        quad(&mut p, &mut i, 0.0, 0.0, 0.0, 1.0, 1.5);
        quad(&mut p, &mut i, 1.005, 0.0, 0.0, 1.0, 1.5);
        assert_eq!(ilots(&p, Some(&i)).nombre, 2);
    }

    #[test]
    fn ilots_independants_de_l_ordre_des_triangles() {
        let (mut p, mut i) = (Vec::new(), Vec::new());
        quad(&mut p, &mut i, 0.0, 0.0, 0.0, 1.0, 1.0);
        quad(&mut p, &mut i, 1.0, 0.0, 0.0, 1.0, 1.0);
        quad(&mut p, &mut i, 5.0, 0.0, 0.0, 1.0, 1.0);
        let a = ilots(&p, Some(&i));
        let mut inverse: Vec<u32> = i.chunks(3).rev().flatten().copied().collect();
        let b = ilots(&p, Some(&inverse));
        assert_eq!(a, b);
        inverse.reverse();
        assert_eq!(a, ilots(&p, Some(&inverse)));
        assert_eq!(a.nombre, 2);
    }

    #[test]
    fn grand_ilot_est_un_mur_rideau() {
        let (mut p, mut i) = (Vec::new(), Vec::new());
        quad(&mut p, &mut i, 0.0, 0.0, 0.0, 12.0, 30.0);
        quad(&mut p, &mut i, 20.0, 0.0, 0.0, 1.2, 1.5);
        let r = ilots(&p, Some(&i));
        assert_eq!(r.mur_rideau, vec![true, false]);
        assert_eq!(uv_ilot(&r, 0), [0.0, 1.0]);
        assert_eq!(uv_ilot(&r, 4), [1.0, 0.0]);
    }

    #[test]
    fn donnees_hostiles_sans_panique() {
        assert_eq!(ilots(&[], None).nombre, 0);
        let p = [
            [0.0, 0.0, 0.0],
            [f32::NAN, 1.0, 0.0],
            [1.0, 0.0, f32::INFINITY],
            [1.0, 1.0, 0.0],
        ];
        // Indices hors bornes, nombre d'indices pas multiple de 3.
        let r = ilots(&p, Some(&[0, 1, 99, 0, 3, 2, 7]));
        assert_eq!(r.par_sommet.len(), 4);
        assert!(r.par_sommet.iter().all(|&k| k < r.nombre));
        // Sans indices : triangles dans l'ordre (le 4e sommet est seul).
        let r = ilots(&p, None);
        assert_eq!(r.nombre, 2);
    }

    #[test]
    fn graine_stable_et_distincte() {
        let o = Vec3::new(-11_157.0, 12.0, 8_000.0);
        // Quelques millimètres de bruit de placement (flottants) : même graine.
        assert_eq!(graine_ilot(o, 3), graine_ilot(o + Vec3::splat(0.004), 3));
        // Îlot voisin, instance voisine (immeuble copié 30 m plus loin) : graines différentes.
        assert_ne!(graine_ilot(o, 3), graine_ilot(o, 4));
        assert_ne!(graine_ilot(o, 3), graine_ilot(o + Vec3::X * 30.0, 3));
        // Valeurs figées : toute modification du tirage doit aussi changer vitres_allumees.wesl.
        assert_eq!(melange32(0), 129_708_002);
        assert_eq!(melange32(1), 2_831_084_092);
        // Non fini : pas de panique.
        let _ = graine_ilot(Vec3::NAN, 0);
        let _ = graine_cellule(Vec3::INFINITY);
    }

    #[test]
    fn cellules_de_mur_rideau() {
        let a = graine_cellule(Vec3::new(0.1, 0.1, 0.0));
        assert_eq!(a, graine_cellule(Vec3::new(1.5, 3.1, 0.0)), "même cellule");
        assert_ne!(
            a,
            graine_cellule(Vec3::new(1.7, 0.1, 0.0)),
            "cellule voisine en largeur"
        );
        assert_ne!(a, graine_cellule(Vec3::new(0.1, 3.3, 0.0)), "étage suivant");
        assert_eq!(cellule_mur_rideau(Vec3::new(-0.1, -0.1, 0.0)), [-1, -1, 0]);
    }

    #[test]
    fn part_selon_l_heure() {
        let nuit = -20.0;
        assert!((0.32..=0.38).contains(&part_allumee(21.0, nuit)));
        assert!((0.04..=0.06).contains(&part_allumee(4.0, nuit)));
        assert!(part_allumee(3.0, nuit) < 0.08);
        assert!(part_allumee(21.0, nuit) > 4.0 * part_allumee(3.5, nuit));
        // Midi, soleil haut : rien d'allumé, quelle que soit l'heure du profil.
        assert_eq!(part_allumee(12.0, 50.0), 0.0);
        assert_eq!(part_allumee(21.0, SOLEIL_JOUR_DEG), 0.0);
        // Crépuscule : la part monte avec l'obscurité.
        let crepuscule = part_allumee(19.0, 0.0);
        assert!(crepuscule > 0.0 && crepuscule < part_allumee(19.0, SOLEIL_NUIT_DEG));
        // Continu à minuit, et heure hors bornes ramenée.
        assert!((part_allumee(23.999, nuit) - part_allumee(0.0, nuit)).abs() < 1e-3);
        assert_eq!(part_allumee(45.0, nuit), part_allumee(21.0, nuit));
        for h in 0..240 {
            let p = part_allumee(h as f32 * 0.1, nuit);
            assert!((0.0..=1.0).contains(&p), "h={h} p={p}");
        }
        assert_eq!(part_allumee(f32::NAN, nuit), 0.0);
        assert_eq!(part_allumee(21.0, f32::NAN), 0.0);
    }

    #[test]
    fn allumage_suit_la_part() {
        let graines: Vec<u32> = (0..20_000)
            .map(|i| graine_ilot(Vec3::new(i as f32, 0.0, 0.0), 0))
            .collect();
        for part in [0.05, 0.3, 0.35] {
            let n = graines.iter().filter(|&&g| fenetre_allumee(g, 7, part)).count();
            let mesuree = n as f32 / graines.len() as f32;
            assert!((mesuree - part).abs() < 0.02, "part {part} mesurée {mesuree}");
        }
        // Part qui baisse : une fenêtre allumée à 0,3 l'était déjà à 0,6 (extinction une par une).
        for &g in &graines {
            if fenetre_allumee(g, 7, 0.3) {
                assert!(fenetre_allumee(g, 7, 0.6));
            }
        }
        // Une autre nuit, d'autres fenêtres.
        let memes = graines
            .iter()
            .filter(|&&g| fenetre_allumee(g, 7, 0.3) == fenetre_allumee(g, 8, 0.3))
            .count();
        assert!(memes < graines.len() * 9 / 10);
        assert!(!fenetre_allumee(1, 0, f32::NAN));
    }

    #[test]
    fn luminance_d_essai_bornee() {
        assert_eq!(luminance_essai(" 8 "), Some(8.0));
        assert_eq!(luminance_essai("0"), Some(0.0));
        for non in ["", "abc", "-1", "1001", "NaN", "inf"] {
            assert_eq!(luminance_essai(non), None, "{non}");
        }
    }

    #[test]
    fn couleurs_surtout_chaudes() {
        let mut chaudes = 0;
        for g in 0..5_000u32 {
            let (c, f) = couleur_fenetre(melange32(g));
            assert!(c.iter().all(|v| (0.0..=1.0).contains(v)));
            assert!((0.3..=1.0).contains(&f));
            if c[2] <= 0.22 {
                chaudes += 1;
            }
        }
        // 88 % chaudes (2 700 à 3 500 K), 12 % froides.
        assert!(chaudes > 4_250 && chaudes < 4_550, "{chaudes}");
    }

    #[test]
    fn profondeur_bornee_et_variee() {
        let mut min = f32::INFINITY;
        let mut max: f32 = 0.0;
        let mut rideaux = 0;
        for g in 0..2_000u32 {
            let g = melange32(g);
            let haut = profondeur(0.7 * ETAGE_M, 0.0, g);
            let bas = profondeur(0.0, 0.0, g);
            assert!(bas < haut, "bas de l'étage plus sombre");
            let a = profondeur(2.5, 0.05 * RIDEAU_M, g);
            let b = profondeur(2.5, 0.95 * RIDEAU_M, g);
            if (a - b).abs() > 0.2 {
                rideaux += 1;
            }
            for v in [bas, haut, a, b] {
                assert!((0.13..=1.0).contains(&v), "{v}");
                min = min.min(v);
                max = max.max(v);
            }
        }
        assert!(min < 0.2 && max > 0.99);
        assert!((500..900).contains(&rideaux), "{rideaux}");
        assert_eq!(profondeur(f32::NAN, 0.0, 1), 1.0);
    }
}

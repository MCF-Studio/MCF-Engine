//! Fichiers du relief (E-24, `mcf/docs/relief-pages.md`) : tuiles (projet v1) et pages (projet v2), lecture sur
//! plusieurs fils, écriture atomique, migration v1 → v2 exacte.
//!
//! ```text
//! v1 : relief/t_XXX_ZZZ.png    une image par tuile (bords partagés)
//! v2 : relief/page_XX_ZZ.png   une image par page de PAGE_TUILES × PAGE_TUILES tuiles (bords partagés)
//! ```
//!
//! Les deux formats gardent les mêmes codes 16 bits (`altitude_min_m` → 0, `altitude_max_m` → 65 535, gros-boutiste).
//!
//! Menaces couvertes (spec § 4) : taille de fichier plafonnée avant lecture, dimensions et type lus dans l'en-tête
//! avant le décodage (`png::Limits` = taille attendue + 1 Kio), taille attendue calculée depuis le manifeste, page
//! absente = erreur, mélange v1 / v2 refusé, liens symboliques refusés, noms construits par le code. Lecture
//! parallèle déterministe : chaque échantillon d'un bord partagé vient toujours du même fichier (le dernier dans
//! l'ordre z puis x, comme l'ancien lecteur séquentiel), quel que soit l'ordre de fin des fils.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::io::{
    FICHIER_MANIFESTE, MAX_MANIFESTE, ecrire_json, erreur, lire_borne, lire_json, verifier_pas_lien,
};
use crate::manifeste::{Manifeste, PAGE_TUILES, VERSION_PAGES};
use crate::relief::Relief;

/// Dossier du relief dans le projet.
pub const DOSSIER: &str = "relief";
/// Plafond d'une tuile PNG (v1).
pub const MAX_TUILE: u64 = 16 * 1024 * 1024;
/// Plafond minimal d'une page PNG (v2). Une page plus grande que 513 × 513 (tuiles fines) reçoit un plafond
/// proportionnel à sa taille brute (voir `plafond_page`).
pub const MAX_PAGE: u64 = 2 * 1024 * 1024;
/// Fils de décodage au plus.
pub const MAX_FILS: usize = 8;
/// Mémoire maximale des tampons de décodage en vol (fils + file d'attente), en octets.
const BUDGET_TAMPONS: usize = 96 * 1024 * 1024;
/// Journal de la migration (spec § 5, étape 4).
pub const FICHIER_JOURNAL: &str = "migration.json";
/// Plafond du journal (15 625 tuiles ≈ 1,3 Mo).
pub const MAX_JOURNAL: u64 = 8 * 1024 * 1024;
/// Valeur du champ `format` du journal.
pub const FORMAT_JOURNAL: &str = "mcfcarte-migration-relief";
/// Version du journal.
pub const VERSION_JOURNAL: u32 = 1;
/// Commande à donner quand une carte v2 contient encore des tuiles v1.
pub const COMMANDE_FINIR: &str = "cargo run -p mcf_carte --example migrer_relief -- <dossier> --finir";

/// Nom du fichier d'une tuile (v1).
pub fn nom_tuile(x: usize, z: usize) -> String {
    format!("t_{x:03}_{z:03}.png")
}

/// Nom du fichier d'une page (v2).
pub fn nom_page(x: usize, z: usize) -> String {
    format!("page_{x:02}_{z:02}.png")
}

/// Fichier de tuile v1 (motif `t_*.png`), refusé dans une carte v2.
pub fn est_nom_tuile(nom: &str) -> bool {
    nom.starts_with("t_") && nom.ends_with(".png")
}

/// Échantillons par côté de tuile (bords partagés compris).
pub fn cote_tuile(m: &Manifeste) -> usize {
    (f64::from(m.tuile_m) / m.resolution_relief_m).round() as usize + 1
}

/// Code 16 bits d'une altitude (même formule depuis le format v1).
pub fn code(h: f32, m: &Manifeste) -> u16 {
    let (a, b) = (m.altitude_min_m, m.altitude_max_m);
    (((f64::from(h) - a) / (b - a)) * 65535.0)
        .round()
        .clamp(0.0, 65535.0) as u16
}

/// Altitude d'un code 16 bits.
pub fn altitude(code: u16, m: &Manifeste) -> f32 {
    let (a, b) = (m.altitude_min_m, m.altitude_max_m);
    (a + f64::from(code) / 65535.0 * (b - a)) as f32
}

/// Grille des codes 16 bits du relief, ligne par ligne (Z puis X), comme `Relief::h`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrilleCodes {
    /// Échantillons en X.
    pub nx: usize,
    /// Échantillons en Z.
    pub nz: usize,
    /// Codes.
    pub codes: Vec<u16>,
}

impl GrilleCodes {
    fn vide(m: &Manifeste) -> Self {
        let (nx, nz) = m.echantillons();
        Self {
            nx,
            nz,
            codes: vec![0; nx * nz],
        }
    }

    /// Codes d'un relief en mémoire.
    pub fn depuis_relief(r: &Relief, m: &Manifeste) -> Self {
        Self {
            nx: r.nx,
            nz: r.nz,
            codes: r.h.iter().map(|&h| code(h, m)).collect(),
        }
    }
}

/// Un fichier du relief (tuile ou page) et sa place dans la grille.
#[derive(Debug, Clone)]
struct Morceau {
    /// Indices du morceau (tuile ou page) en X et Z.
    mx: usize,
    mz: usize,
    /// Premier échantillon couvert.
    x0: usize,
    z0: usize,
    /// Échantillons couverts par côté (bords partagés compris).
    cx: usize,
    cz: usize,
    /// Dernier morceau de sa ligne / de sa colonne : il garde aussi son dernier échantillon.
    dernier_x: bool,
    dernier_z: bool,
    nom: String,
    plafond: u64,
}

impl Morceau {
    fn octets_bruts(&self) -> usize {
        self.cx * self.cz * 2
    }

    /// Échantillons que ce morceau écrit dans la grille : tout sauf son dernier rang et sa dernière colonne, que le
    /// morceau suivant (plus loin dans l'ordre z puis x) recouvre. C'est la règle de l'ancien lecteur séquentiel
    /// (« le dernier lu gagne »), rendue indépendante de l'ordre de fin des fils.
    fn plage(&self, nx: usize, nz: usize) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let fx = (self.x0 + self.cx - 1 + usize::from(self.dernier_x)).min(nx);
        let fz = (self.z0 + self.cz - 1 + usize::from(self.dernier_z)).min(nz);
        (self.x0..fx, self.z0..fz)
    }
}

/// Plafond d'une page selon sa taille brute : au moins `MAX_PAGE`, plus une marge pour un PNG non compressé.
fn plafond_page(octets_bruts: usize) -> u64 {
    MAX_PAGE.max((octets_bruts + octets_bruts / 32 + 64 * 1024) as u64)
}

fn tuile(m: &Manifeste, x: usize, z: usize) -> Morceau {
    let n = cote_tuile(m);
    let (tx, tz) = m.tuiles();
    Morceau {
        mx: x,
        mz: z,
        x0: x * (n - 1),
        z0: z * (n - 1),
        cx: n,
        cz: n,
        dernier_x: x + 1 == tx,
        dernier_z: z + 1 == tz,
        nom: nom_tuile(x, z),
        plafond: MAX_TUILE,
    }
}

fn tuiles(m: &Manifeste) -> Vec<Morceau> {
    let (tx, tz) = m.tuiles();
    (0..tz)
        .flat_map(|z| (0..tx).map(move |x| (x, z)))
        .map(|(x, z)| tuile(m, x, z))
        .collect()
}

/// Page `(px, pz)` : premier échantillon et nombre d'échantillons par côté.
fn page(m: &Manifeste, px: usize, pz: usize) -> Morceau {
    let n = cote_tuile(m);
    let (tx, tz) = m.tuiles();
    let (pages_x, pages_z) = m.pages();
    let tuiles_x = PAGE_TUILES.min(tx - px * PAGE_TUILES);
    let tuiles_z = PAGE_TUILES.min(tz - pz * PAGE_TUILES);
    let (cx, cz) = (tuiles_x * (n - 1) + 1, tuiles_z * (n - 1) + 1);
    Morceau {
        mx: px,
        mz: pz,
        x0: px * PAGE_TUILES * (n - 1),
        z0: pz * PAGE_TUILES * (n - 1),
        cx,
        cz,
        dernier_x: px + 1 == pages_x,
        dernier_z: pz + 1 == pages_z,
        nom: nom_page(px, pz),
        plafond: plafond_page(cx * cz * 2),
    }
}

fn pages(m: &Manifeste) -> Vec<Morceau> {
    let (px, pz) = m.pages();
    (0..pz)
        .flat_map(|z| (0..px).map(move |x| (x, z)))
        .map(|(x, z)| page(m, x, z))
        .collect()
}

/// Décode un PNG 16 bits en niveaux de gris de `cx × cz` échantillons. En-tête vérifié avant le décodage.
fn decoder(octets: Vec<u8>, cx: usize, cz: usize) -> Result<Vec<u16>, String> {
    let brut = cx * cz * 2;
    let mut dec = png::Decoder::new(Cursor::new(octets));
    dec.set_limits(png::Limits { bytes: brut + 1024 });
    let mut lecteur = dec.read_info().map_err(|e| e.to_string())?;
    let info = lecteur.info();
    if info.width as usize != cx
        || info.height as usize != cz
        || info.color_type != png::ColorType::Grayscale
        || info.bit_depth != png::BitDepth::Sixteen
    {
        return Err(format!("image attendue : {cx}×{cz}, niveaux de gris 16 bits"));
    }
    let mut tampon = vec![0u8; brut];
    lecteur.next_frame(&mut tampon).map_err(|e| e.to_string())?;
    Ok(tampon
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_be_bytes(c))
        .collect())
}

/// Encode `cx × cz` codes en PNG 16 bits en niveaux de gris.
fn encoder(cx: usize, cz: usize, code_en: impl Fn(usize, usize) -> u16) -> Result<Vec<u8>, String> {
    let mut donnees = Vec::with_capacity(cx * cz * 2);
    for dz in 0..cz {
        for dx in 0..cx {
            donnees.extend_from_slice(&code_en(dx, dz).to_be_bytes());
        }
    }
    let mut sortie = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut sortie, cx as u32, cz as u32);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Sixteen);
        let mut w = enc.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(&donnees).map_err(|e| e.to_string())?;
        w.finish().map_err(|e| e.to_string())?;
    }
    Ok(sortie)
}

/// Résultat d'un fil : codes du morceau et, si demandé, SHA-256 des octets du fichier.
type Lu = (Vec<u16>, Option<[u8; 32]>);

fn lire_morceau(dossier: &Path, m: &Morceau, empreinte: bool) -> Result<Lu, String> {
    let chemin = dossier.join(&m.nom);
    let octets = lire_borne(&chemin, m.plafond)?;
    let sha = empreinte.then(|| Sha256::digest(&octets).into());
    let codes = decoder(octets, m.cx, m.cz).map_err(|e| erreur(&chemin, e))?;
    Ok((codes, sha))
}

fn nombre_fils(morceaux: &[Morceau]) -> usize {
    let brut = morceaux
        .iter()
        .map(Morceau::octets_bruts)
        .max()
        .unwrap_or(1)
        .max(1);
    let disponibles = std::thread::available_parallelism().map_or(1, |n| n.get());
    // Fils + file d'attente de même taille : 2 tampons par fil au plus.
    (BUDGET_TAMPONS / (2 * brut))
        .clamp(1, MAX_FILS)
        .min(disponibles)
        .min(morceaux.len())
        .max(1)
}

/// Lit et décode les morceaux sur `nombre_fils` fils. `appliquer` tourne sur le fil appelant, dans l'ordre de fin
/// des fils : il doit donner le même résultat quel que soit cet ordre (voir `Morceau::plage`). Une erreur arrête
/// la lecture ; l'erreur rendue est celle du plus petit indice vu.
fn lire_morceaux(
    dossier: &Path,
    morceaux: &[Morceau],
    empreinte: bool,
    mut appliquer: impl FnMut(&Morceau, &[u16], Option<[u8; 32]>) -> Result<(), String>,
) -> Result<(), String> {
    if morceaux.is_empty() {
        return Ok(());
    }
    let fils = nombre_fils(morceaux);
    let suivant = AtomicUsize::new(0);
    let arret = AtomicBool::new(false);
    let mut premiere: Option<(usize, String)> = None;
    std::thread::scope(|s| {
        let (envoi, reception) = mpsc::sync_channel::<(usize, Result<Lu, String>)>(fils);
        for _ in 0..fils {
            let envoi = envoi.clone();
            let (suivant, arret) = (&suivant, &arret);
            s.spawn(move || {
                while !arret.load(Ordering::Relaxed) {
                    let i = suivant.fetch_add(1, Ordering::Relaxed);
                    let Some(m) = morceaux.get(i) else { break };
                    let r = lire_morceau(dossier, m, empreinte);
                    let echec = r.is_err();
                    if envoi.send((i, r)).is_err() || echec {
                        arret.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            });
        }
        drop(envoi);
        for (i, r) in reception {
            let r = r.and_then(|(codes, sha)| {
                if premiere.is_none() {
                    appliquer(&morceaux[i], &codes, sha)
                } else {
                    Ok(())
                }
            });
            if let Err(e) = r {
                arret.store(true, Ordering::Relaxed);
                if premiere.as_ref().is_none_or(|(j, _)| i < *j) {
                    premiere = Some((i, e));
                }
            }
        }
    });
    match premiere {
        Some((_, e)) => Err(e),
        None => Ok(()),
    }
}

/// Copie les échantillons possédés par le morceau (voir `Morceau::plage`).
fn copier(m: &Morceau, codes: &[u16], nx: usize, nz: usize, mut ecrire: impl FnMut(usize, u16)) {
    let (px, pz) = m.plage(nx, nz);
    for iz in pz {
        let ligne = (iz - m.z0) * m.cx;
        for ix in px.clone() {
            ecrire(iz * nx + ix, codes[ligne + ix - m.x0]);
        }
    }
}

/// Dossier `relief/` d'une carte v2 : refuse un fichier de tuile v1 (mélange de formats, spec § 4).
fn verifier_sans_tuiles(d: &Path) -> Result<(), String> {
    let restantes = tuiles_presentes(d)?;
    if let Some(premiere) = restantes.first() {
        return Err(erreur(
            &d.join(premiere),
            format!(
                "carte v2 (relief en pages) avec {} fichier(s) de tuile v1 : migration pas terminée ou outil pas \
                 à jour. Terminer avec : {COMMANDE_FINIR}",
                restantes.len()
            ),
        ));
    }
    Ok(())
}

/// Fichiers `t_*.png` du dossier, triés.
fn tuiles_presentes(d: &Path) -> Result<Vec<String>, String> {
    let mut v = Vec::new();
    for entree in fs::read_dir(d).map_err(|e| erreur(d, e))? {
        let nom = entree.map_err(|e| erreur(d, e))?.file_name();
        let nom = nom.to_string_lossy();
        if est_nom_tuile(&nom) {
            v.push(nom.into_owned());
        }
    }
    v.sort();
    Ok(v)
}

/// Morceaux à lire pour le format de la carte (tuiles en v1, pages en v2), après les contrôles du dossier.
fn morceaux_a_lire(dossier: &Path, m: &Manifeste) -> Result<(PathBuf, Vec<Morceau>), String> {
    let d = dossier.join(DOSSIER);
    verifier_pas_lien(&d)?;
    if m.relief_en_pages() {
        verifier_sans_tuiles(&d)?;
        Ok((d, pages(m)))
    } else {
        Ok((d, tuiles(m)))
    }
}

/// Lit le relief d'une carte (v1 ou v2) en altitudes.
pub fn lire_relief(dossier: &Path, m: &Manifeste) -> Result<Relief, String> {
    let (d, morceaux) = morceaux_a_lire(dossier, m)?;
    let mut r = Relief::plat(m, 0.0);
    let (nx, nz) = (r.nx, r.nz);
    let table: Vec<f32> = (0..=u16::MAX).map(|c| altitude(c, m)).collect();
    lire_morceaux(&d, &morceaux, false, |mo, codes, _| {
        copier(mo, codes, nx, nz, |i, c| r.h[i] = table[usize::from(c)]);
        Ok(())
    })?;
    Ok(r)
}

/// Lit le relief d'une carte (v1 ou v2) en codes 16 bits, sans conversion.
pub fn lire_codes(dossier: &Path, m: &Manifeste) -> Result<GrilleCodes, String> {
    let (d, morceaux) = morceaux_a_lire(dossier, m)?;
    let mut g = GrilleCodes::vide(m);
    let (nx, nz) = (g.nx, g.nz);
    lire_morceaux(&d, &morceaux, false, |mo, codes, _| {
        copier(mo, codes, nx, nz, |i, c| g.codes[i] = c);
        Ok(())
    })?;
    Ok(g)
}

/// Code de l'échantillon `(ix, iz)` d'un morceau, bornes de la grille appliquées comme l'ancien encodeur.
fn encoder_morceau(
    mo: &Morceau,
    nx: usize,
    nz: usize,
    code_en: impl Fn(usize) -> u16,
) -> Result<Vec<u8>, String> {
    encoder(mo.cx, mo.cz, |dx, dz| {
        let ix = (mo.x0 + dx).min(nx - 1);
        let iz = (mo.z0 + dz).min(nz - 1);
        code_en(iz * nx + ix)
    })
}

/// Écrit le relief modifié dans `cible/relief/`, au format de la carte : en v1 les tuiles sales, en v2 les pages
/// qui contiennent une tuile sale (sans doublon). Écriture atomique de chaque fichier. Ne touche pas au manifeste.
pub(crate) fn ecrire_relief(
    cible: &Path,
    m: &Manifeste,
    r: &Relief,
    tuiles_sales: &BTreeSet<(usize, usize)>,
) -> Result<(), String> {
    if tuiles_sales.is_empty() {
        return Ok(());
    }
    let d = cible.join(DOSSIER);
    fs::create_dir_all(&d).map_err(|e| erreur(&d, e))?;
    verifier_pas_lien(&d)?;
    let morceaux: Vec<Morceau> = if m.relief_en_pages() {
        let sales: BTreeSet<(usize, usize)> = tuiles_sales
            .iter()
            .map(|&(x, z)| (x / PAGE_TUILES, z / PAGE_TUILES))
            .collect();
        // Ordre z puis x, comme à la lecture.
        let mut v: Vec<_> = sales.into_iter().map(|(x, z)| page(m, x, z)).collect();
        v.sort_by_key(|p| (p.mz, p.mx));
        v
    } else {
        let (tx, tz) = m.tuiles();
        tuiles_sales
            .iter()
            .filter(|&&(x, z)| x < tx && z < tz)
            .map(|&(x, z)| tuile(m, x, z))
            .collect()
    };
    for mo in &morceaux {
        let octets = encoder_morceau(mo, r.nx, r.nz, |i| code(r.h[i], m))?;
        let chemin = d.join(&mo.nom);
        mcf_map::write_atomic(&chemin, &octets).map_err(|e| erreur(&chemin, e))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Migration v1 → v2 (spec § 5)
// ---------------------------------------------------------------------------------------------------------------

/// Journal de la migration : SHA-256 de chaque tuile lue à l'étape 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    /// Toujours `FORMAT_JOURNAL`.
    pub format: String,
    /// Toujours `VERSION_JOURNAL`.
    pub version: u32,
    /// Nom de tuile → SHA-256 en hexadécimal minuscule.
    pub tuiles: BTreeMap<String, String>,
}

impl Journal {
    fn valider(&self, m: &Manifeste) -> Result<(), String> {
        if self.format != FORMAT_JOURNAL || self.version != VERSION_JOURNAL {
            return Err(format!(
                "journal attendu : « {FORMAT_JOURNAL} » en version {VERSION_JOURNAL}"
            ));
        }
        let (tx, tz) = m.tuiles();
        if self.tuiles.len() > tx * tz {
            return Err("journal : plus de tuiles que la carte".into());
        }
        let noms: BTreeSet<String> = tuiles(m).into_iter().map(|t| t.nom).collect();
        for (nom, sha) in &self.tuiles {
            if !noms.contains(nom) {
                return Err(format!("journal : tuile inconnue « {nom} »"));
            }
            if sha.len() != 64
                || !sha
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(format!("journal : empreinte invalide pour « {nom} »"));
            }
        }
        Ok(())
    }
}

fn hex(sha: &[u8; 32]) -> String {
    sha.iter().map(|b| format!("{b:02x}")).collect()
}

/// Résultat des étapes 1 à 4 (rien n'est encore basculé : la carte reste v1).
#[derive(Debug, Clone)]
pub struct Preparation {
    /// Manifeste v1 lu au début.
    pub manifeste: Manifeste,
    /// Tuiles lues.
    pub tuiles: usize,
    /// Pages écrites.
    pub pages: usize,
    /// Octets des tuiles lues.
    pub octets_tuiles: u64,
    /// Octets des pages écrites.
    pub octets_pages: u64,
}

/// Rapport de `finir_migration`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fin {
    /// Tuiles supprimées.
    pub tuiles_supprimees: usize,
    /// Journal supprimé.
    pub journal_supprime: bool,
}

fn lire_manifeste(dossier: &Path) -> Result<Manifeste, String> {
    verifier_pas_lien(dossier)?;
    let m: Manifeste = lire_json(&dossier.join(FICHIER_MANIFESTE), MAX_MANIFESTE)?;
    m.valider().map_err(|e| format!("manifeste : {e}"))?;
    Ok(m)
}

/// Étapes 1 à 3 dans `sortie` (peut être `dossier/relief` ou un dossier d'essai) : lit les tuiles de `dossier`
/// (ordre du lecteur v1), écrit les pages, les relit et compare code par code. Rend la grille, le journal et les
/// tailles. Rien d'autre n'est écrit.
pub fn ecrire_pages_verifiees(
    dossier: &Path,
    sortie: &Path,
) -> Result<(Manifeste, GrilleCodes, Journal, Preparation), String> {
    let m = lire_manifeste(dossier)?;
    if m.relief_en_pages() {
        return Err("carte déjà en v2 (relief en pages) : rien à migrer".into());
    }
    // Étape 1 : codes des tuiles, avec l'empreinte de chaque fichier lu.
    let d = dossier.join(DOSSIER);
    verifier_pas_lien(&d)?;
    let morceaux = tuiles(&m);
    let mut g = GrilleCodes::vide(&m);
    let (nx, nz) = (g.nx, g.nz);
    let mut journal = Journal {
        format: FORMAT_JOURNAL.into(),
        version: VERSION_JOURNAL,
        tuiles: BTreeMap::new(),
    };
    let mut octets_tuiles = 0u64;
    lire_morceaux(&d, &morceaux, true, |mo, codes, sha| {
        copier(mo, codes, nx, nz, |i, c| g.codes[i] = c);
        let sha = sha.ok_or("empreinte absente")?;
        journal.tuiles.insert(mo.nom.clone(), hex(&sha));
        Ok(())
    })?;
    for mo in &morceaux {
        octets_tuiles += fs::metadata(d.join(&mo.nom)).map_or(0, |x| x.len());
    }
    // Étape 2 : pages, écriture atomique.
    fs::create_dir_all(sortie).map_err(|e| erreur(sortie, e))?;
    verifier_pas_lien(sortie)?;
    let les_pages = pages(&m);
    let mut octets_pages = 0u64;
    for p in &les_pages {
        let octets = encoder_morceau(p, nx, nz, |i| g.codes[i])?;
        octets_pages += octets.len() as u64;
        let chemin = sortie.join(&p.nom);
        mcf_map::write_atomic(&chemin, &octets).map_err(|e| erreur(&chemin, e))?;
    }
    // Étape 3 : relecture et comparaison de chaque échantillon de chaque page (bords partagés compris).
    let mut ecarts = 0usize;
    lire_morceaux(sortie, &les_pages, false, |p, codes, _| {
        for dz in 0..p.cz {
            for dx in 0..p.cx {
                let (ix, iz) = ((p.x0 + dx).min(nx - 1), (p.z0 + dz).min(nz - 1));
                if codes[dz * p.cx + dx] != g.codes[iz * nx + ix] {
                    ecarts += 1;
                }
            }
        }
        Ok(())
    })?;
    if ecarts > 0 {
        return Err(format!(
            "pages relues différentes des tuiles : {ecarts} écart(s). Manifeste non touché, carte toujours v1."
        ));
    }
    let prep = Preparation {
        manifeste: m.clone(),
        tuiles: morceaux.len(),
        pages: les_pages.len(),
        octets_tuiles,
        octets_pages,
    };
    Ok((m, g, journal, prep))
}

/// Étapes 1 à 4 dans la carte : pages vérifiées dans `relief/`, puis journal. La carte reste v1 (le lecteur v1
/// ignore les pages et le journal).
pub fn preparer_migration(dossier: &Path) -> Result<Preparation, String> {
    let d = dossier.join(DOSSIER);
    let (_, _, journal, prep) = ecrire_pages_verifiees(dossier, &d)?;
    ecrire_json(&d.join(FICHIER_JOURNAL), &journal)?;
    Ok(prep)
}

/// Étape 5 : manifeste en version 2 (point de bascule). Refuse si le manifeste a changé depuis la préparation.
pub fn basculer(dossier: &Path, prep: &Preparation) -> Result<(), String> {
    let mut m = lire_manifeste(dossier)?;
    if m != prep.manifeste {
        return Err("manifeste modifié depuis la préparation : relancer la migration".into());
    }
    if !dossier.join(DOSSIER).join(FICHIER_JOURNAL).is_file() {
        return Err("journal de migration absent : relancer la migration".into());
    }
    m.version = VERSION_PAGES;
    m.valider()?;
    ecrire_json(&dossier.join(FICHIER_MANIFESTE), &m)
}

/// Étape 6 (et reprise `--finir`) : contrôle chaque tuile restante contre son empreinte du journal, puis supprime
/// les tuiles et le journal. Refuse, sans rien supprimer, si la carte est encore v1, si le journal manque alors
/// que des tuiles restent, ou si une tuile restante n'a pas l'empreinte du journal ; le message liste les tuiles
/// en cause.
pub fn finir_migration(dossier: &Path) -> Result<Fin, String> {
    let m = lire_manifeste(dossier)?;
    if !m.relief_en_pages() {
        return Err(
            "carte encore en v1 : la migration n'a pas basculé (manifeste en version 1). Relancer la \
                    migration complète."
                .into(),
        );
    }
    let d = dossier.join(DOSSIER);
    verifier_pas_lien(&d)?;
    let restantes = tuiles_presentes(&d)?;
    let chemin_journal = d.join(FICHIER_JOURNAL);
    let journal_present = match fs::symlink_metadata(&chemin_journal) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(erreur(&chemin_journal, e)),
        Ok(_) => true,
    };
    let liste = |v: &[String]| {
        let mut s = v.iter().take(20).cloned().collect::<Vec<_>>().join(", ");
        if v.len() > 20 {
            s.push_str(&format!(" … ({} au total)", v.len()));
        }
        s
    };
    if !journal_present {
        if restantes.is_empty() {
            return Ok(Fin {
                tuiles_supprimees: 0,
                journal_supprime: false,
            });
        }
        return Err(format!(
            "journal de migration absent : {} tuile(s) restante(s) non contrôlables, rien n'est supprimé : {}",
            restantes.len(),
            liste(&restantes)
        ));
    }
    let journal: Journal = lire_json(&chemin_journal, MAX_JOURNAL)?;
    journal.valider(&m).map_err(|e| erreur(&chemin_journal, e))?;
    let mut en_cause = Vec::new();
    for nom in &restantes {
        let chemin = d.join(nom);
        let ok = journal.tuiles.get(nom).is_some_and(|attendu| {
            lire_borne(&chemin, MAX_TUILE).is_ok_and(|o| hex(&Sha256::digest(&o).into()) == *attendu)
        });
        if !ok {
            en_cause.push(nom.clone());
        }
    }
    if !en_cause.is_empty() {
        return Err(format!(
            "{} tuile(s) absente(s) du journal, illisible(s) ou modifiée(s) après la migration, rien n'est \
             supprimé : {}",
            en_cause.len(),
            liste(&en_cause)
        ));
    }
    for nom in &restantes {
        let chemin = d.join(nom);
        fs::remove_file(&chemin).map_err(|e| erreur(&chemin, e))?;
    }
    fs::remove_file(&chemin_journal).map_err(|e| erreur(&chemin_journal, e))?;
    Ok(Fin {
        tuiles_supprimees: restantes.len(),
        journal_supprime: true,
    })
}

/// Migration complète v1 → v2, étapes 1 à 6, dans l'ordre fixe de la spec.
pub fn migrer(dossier: &Path) -> Result<(Preparation, Fin), String> {
    let prep = preparer_migration(dossier)?;
    basculer(dossier, &prep)?;
    let fin = finir_migration(dossier)?;
    Ok((prep, fin))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carte::Carte;
    use crate::ids::Id;
    use crate::manifeste::VERSION_TUILES;
    use crate::relief::Pinceau;

    fn dossier_test(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcf_relief_pages_{nom}_{}", Id::nouveau()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    /// 1 280 m, tuiles de 128 m à 4 m : 10 × 10 tuiles de 33 échantillons, 2 × 2 pages (8 + 2 tuiles par côté).
    fn manifeste_petit(version: u32) -> Manifeste {
        let mut m = Manifeste::nouveau("pages", 1280.0);
        m.tuile_m = 128;
        m.resolution_relief_m = 4.0;
        m.version = version;
        m.valider().expect("manifeste");
        m
    }

    fn carte_relief(version: u32) -> Carte {
        let mut c = Carte::nouvelle(manifeste_petit(version)).expect("carte");
        c.pinceau(Pinceau::Lever, [-300.0, -200.0], 250.0, 40.0, 0.0);
        c.pinceau(Pinceau::Lever, [400.0, 450.0], 200.0, 25.0, 0.0);
        c.pinceau(Pinceau::Abaisser, [0.0, 0.0], 150.0, 10.0, 0.0);
        c
    }

    fn noms(d: &Path, motif: impl Fn(&str) -> bool) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(d.join(DOSSIER))
            .expect("relief")
            .map(|e| e.expect("entrée").file_name().to_string_lossy().into_owned())
            .filter(|n| motif(n))
            .collect();
        v.sort();
        v
    }

    /// Lecteur séquentiel de référence : décode les tuiles dans l'ordre z puis x et écrase tout (ancien lecteur v1).
    fn reference_v1(d: &Path, m: &Manifeste) -> GrilleCodes {
        let mut g = GrilleCodes::vide(m);
        for t in tuiles(m) {
            let o = fs::read(d.join(DOSSIER).join(&t.nom)).expect("tuile");
            let codes = decoder(o, t.cx, t.cz).expect("décoder");
            for dz in 0..t.cz {
                for dx in 0..t.cx {
                    let (ix, iz) = (t.x0 + dx, t.z0 + dz);
                    if ix < g.nx && iz < g.nz {
                        g.codes[iz * g.nx + ix] = codes[dz * t.cx + dx];
                    }
                }
            }
        }
        g
    }

    /// Réécrit chaque tuile avec des codes propres à la tuile : les bords partagés diffèrent d'une tuile à l'autre.
    fn tuiles_aux_bords_differents(d: &Path, m: &Manifeste) {
        for t in tuiles(m) {
            let graine = (t.mx * 7919 + t.mz * 104_729) as u32;
            let o = encoder(t.cx, t.cz, |dx, dz| {
                (graine.wrapping_mul(2_654_435_761) ^ (dx as u32 * 31 + dz as u32 * 17)) as u16
            })
            .expect("encoder");
            fs::write(d.join(DOSSIER).join(&t.nom), o).expect("écrire");
        }
    }

    fn altitudes(g: &GrilleCodes, m: &Manifeste) -> Vec<f32> {
        g.codes.iter().map(|&c| altitude(c, m)).collect()
    }

    fn png_gris(cx: u32, cz: u32, profondeur: png::BitDepth) -> Vec<u8> {
        let octets = if profondeur == png::BitDepth::Sixteen {
            2
        } else {
            1
        };
        encoder_brut(cx, cz, profondeur, &vec![0u8; (cx * cz) as usize * octets])
    }

    fn encoder_brut(cx: u32, cz: u32, profondeur: png::BitDepth, donnees: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut v, cx, cz);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(profondeur);
            let mut w = enc.write_header().expect("en-tête");
            w.write_image_data(donnees).expect("données");
        }
        v
    }

    /// En-tête PNG seul qui annonce `l × h` pixels gris 16 bits.
    fn png_geant(l: u32, h: u32) -> Vec<u8> {
        fn crc(octets: &[u8]) -> u32 {
            let mut c = 0xFFFF_FFFFu32;
            for &o in octets {
                c ^= u32::from(o);
                for _ in 0..8 {
                    c = if c & 1 != 0 {
                        0xEDB8_8320 ^ (c >> 1)
                    } else {
                        c >> 1
                    };
                }
            }
            !c
        }
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut corps = b"IHDR".to_vec();
        corps.extend_from_slice(&l.to_be_bytes());
        corps.extend_from_slice(&h.to_be_bytes());
        corps.extend_from_slice(&[16, 0, 0, 0, 0]);
        v.extend_from_slice(&13u32.to_be_bytes());
        v.extend_from_slice(&corps);
        v.extend_from_slice(&crc(&corps).to_be_bytes());
        v
    }

    #[test]
    fn decoupe_en_pages() {
        let m = manifeste_petit(VERSION_PAGES);
        assert_eq!((m.tuiles(), m.pages(), cote_tuile(&m)), ((10, 10), (2, 2), 33));
        let p = pages(&m);
        let tailles: Vec<_> = p
            .iter()
            .map(|p| (p.nom.as_str(), p.x0, p.z0, p.cx, p.cz))
            .collect();
        assert_eq!(
            tailles,
            [
                ("page_00_00.png", 0, 0, 257, 257),
                ("page_01_00.png", 256, 0, 65, 257),
                ("page_00_01.png", 0, 256, 257, 65),
                ("page_01_01.png", 256, 256, 65, 65),
            ]
        );
        // Carte du jeu : 125 × 125 tuiles de 65 échantillons, 16 × 16 pages de 513 (321 en dernière rangée).
        let mut jeu = Manifeste::nouveau("jeu", 32_000.0);
        jeu.resolution_relief_m = 4.0;
        let p = pages(&jeu);
        assert_eq!((p.len(), p[0].cx, p[15].cx, p[255].cz), (256, 513, 321, 321));
        assert_eq!(p[0].plafond, MAX_PAGE);
        // Les plages possédées couvrent la grille une fois et une seule.
        for m in [&m, &jeu] {
            for morceaux in [tuiles(m), pages(m)] {
                let (nx, nz) = m.echantillons();
                let mut vu = vec![0u8; nx * nz];
                for mo in &morceaux {
                    let (px, pz) = mo.plage(nx, nz);
                    for iz in pz {
                        for ix in px.clone() {
                            vu[iz * nx + ix] += 1;
                        }
                    }
                }
                assert!(vu.iter().all(|&v| v == 1));
            }
        }
    }

    #[test]
    fn aller_retour_v2() {
        let mut c = carte_relief(VERSION_PAGES);
        let d = dossier_test("aller_retour");
        c.enregistrer(Some(&d)).expect("enregistrer");
        assert_eq!(
            noms(&d, |_| true),
            [
                "page_00_00.png",
                "page_00_01.png",
                "page_01_00.png",
                "page_01_01.png"
            ]
        );
        let attendu = GrilleCodes::depuis_relief(&c.relief, &c.manifeste);
        assert_eq!(lire_codes(&d, &c.manifeste).expect("codes"), attendu);
        let relue = Carte::ouvrir(&d).expect("ouvrir");
        assert_eq!(relue.manifeste.version, VERSION_PAGES);
        assert_eq!(relue.relief.h, altitudes(&attendu, &c.manifeste));
        // Trois ouvertures : même résultat (lecture parallèle déterministe).
        for _ in 0..3 {
            assert_eq!(Carte::ouvrir(&d).expect("ouvrir").relief.h, relue.relief.h);
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn enregistrer_v2_reecrit_seulement_les_pages_touchees() {
        let mut c = carte_relief(VERSION_PAGES);
        let d = dossier_test("pages_touchees");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let temoin = b"pas un png".to_vec();
        fs::write(d.join(DOSSIER).join("page_01_01.png"), &temoin).expect("témoin");
        // Coup de pinceau dans la page (0, 0) seulement.
        c.pinceau(Pinceau::Lever, [-500.0, -500.0], 30.0, 5.0, 0.0);
        c.fin_trait();
        assert!(!c.sale.relief.is_empty());
        assert!(
            c.sale
                .relief
                .iter()
                .all(|&(x, z)| x < PAGE_TUILES && z < PAGE_TUILES)
        );
        c.enregistrer(None).expect("enregistrer");
        assert_eq!(
            fs::read(d.join(DOSSIER).join("page_01_01.png")).expect("lire"),
            temoin
        );
        assert!(Carte::ouvrir(&d).is_err(), "page témoin illisible");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn enregistrer_ecrit_le_manifeste_en_dernier() {
        let mut c = carte_relief(VERSION_PAGES);
        let d = dossier_test("ordre");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let manifeste_avant = fs::read(d.join(FICHIER_MANIFESTE)).expect("lire");
        c.manifeste.niveau_eau_m = Some(2.0);
        c.sale.manifeste = true;
        c.pinceau(Pinceau::Lever, [-500.0, -500.0], 30.0, 5.0, 0.0);
        c.fin_trait();
        assert!(c.sale.relief.contains(&(0, 0)));
        // La page à écrire est remplacée par un dossier : son écriture échoue.
        let page = d.join(DOSSIER).join("page_00_00.png");
        fs::remove_file(&page).expect("retirer");
        fs::create_dir_all(page.join("bloque")).expect("dossier");
        assert!(c.enregistrer(None).is_err());
        assert_eq!(
            fs::read(d.join(FICHIER_MANIFESTE)).expect("lire"),
            manifeste_avant,
            "le manifeste ne doit pas être écrit avant le relief"
        );
        fs::remove_dir_all(&page).expect("débloquer");
        c.enregistrer(None).expect("enregistrer");
        assert_eq!(
            Carte::ouvrir(&d).expect("ouvrir").manifeste.niveau_eau_m,
            Some(2.0)
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn carte_v1_reste_v1() {
        let mut c = carte_relief(VERSION_TUILES);
        let d = dossier_test("reste_v1");
        c.enregistrer(Some(&d)).expect("enregistrer");
        assert_eq!(noms(&d, est_nom_tuile).len(), 100);
        let mut relue = Carte::ouvrir(&d).expect("ouvrir");
        assert_eq!(
            relue.relief.h,
            c.relief
                .h
                .iter()
                .map(|&h| altitude(code(h, &c.manifeste), &c.manifeste))
                .collect::<Vec<_>>()
        );
        relue.pinceau(Pinceau::Lever, [100.0, 100.0], 40.0, 5.0, 0.0);
        relue.enregistrer(None).expect("enregistrer");
        assert_eq!(
            Carte::ouvrir(&d).expect("ouvrir").manifeste.version,
            VERSION_TUILES
        );
        assert!(noms(&d, |n| n.starts_with("page_")).is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn migration_v1_vers_v2_exacte() {
        let mut c = carte_relief(VERSION_TUILES);
        let d = dossier_test("migration");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let m = c.manifeste.clone();
        tuiles_aux_bords_differents(&d, &m);
        let reference = reference_v1(&d, &m);
        // Le lecteur parallèle v1 rend exactement la grille du lecteur séquentiel (le dernier lu gagne).
        assert_eq!(lire_codes(&d, &m).expect("codes v1"), reference);
        let h_v1 = Carte::ouvrir(&d).expect("ouvrir v1").relief.h;
        assert_eq!(h_v1, altitudes(&reference, &m));

        let (prep, fin) = migrer(&d).expect("migrer");
        assert_eq!((prep.tuiles, prep.pages), (100, 4));
        assert_eq!(
            fin,
            Fin {
                tuiles_supprimees: 100,
                journal_supprime: true
            }
        );
        assert_eq!(
            noms(&d, |_| true),
            [
                "page_00_00.png",
                "page_00_01.png",
                "page_01_00.png",
                "page_01_01.png"
            ]
        );
        let relue = Carte::ouvrir(&d).expect("ouvrir v2");
        assert_eq!(relue.manifeste.version, VERSION_PAGES);
        let mut m2 = m.clone();
        m2.version = VERSION_PAGES;
        assert_eq!(relue.manifeste, m2, "seule la version change");
        assert_eq!(lire_codes(&d, &relue.manifeste).expect("codes v2"), reference);
        assert_eq!(relue.relief.h, h_v1);
        // Une carte déjà v2 n'est pas migrée deux fois.
        assert!(migrer(&d).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn coupure_avant_et_apres_le_manifeste() {
        let mut c = carte_relief(VERSION_TUILES);
        let d = dossier_test("coupure");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let h = Carte::ouvrir(&d).expect("ouvrir").relief.h;

        // Coupure avant le manifeste : pages et journal écrits, carte toujours v1 et identique.
        let prep = preparer_migration(&d).expect("préparer");
        assert!(d.join(DOSSIER).join(FICHIER_JOURNAL).is_file());
        let v1 = Carte::ouvrir(&d).expect("toujours v1");
        assert_eq!((v1.manifeste.version, &v1.relief.h), (VERSION_TUILES, &h));
        assert!(finir_migration(&d).expect_err("pas basculée").contains("v1"));

        // Coupure après le manifeste : carte refusée (mélange), message qui nomme --finir.
        basculer(&d, &prep).expect("basculer");
        let e = Carte::ouvrir(&d).expect_err("mélange v1 / v2");
        assert!(e.contains("--finir"), "{e}");
        // Coupure au milieu des suppressions : une partie des tuiles est déjà partie.
        for nom in noms(&d, est_nom_tuile).into_iter().take(37) {
            fs::remove_file(d.join(DOSSIER).join(nom)).expect("supprimer");
        }
        let fin = finir_migration(&d).expect("finir");
        assert_eq!(
            fin,
            Fin {
                tuiles_supprimees: 63,
                journal_supprime: true
            }
        );
        assert_eq!(Carte::ouvrir(&d).expect("ouvrir v2").relief.h, h);
        // Rien à finir une seconde fois.
        assert_eq!(
            finir_migration(&d).expect("rien"),
            Fin {
                tuiles_supprimees: 0,
                journal_supprime: false
            }
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn finir_refuse_journal_absent_ou_tuile_modifiee() {
        let mut c = carte_relief(VERSION_TUILES);
        let d = dossier_test("finir");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let prep = preparer_migration(&d).expect("préparer");
        basculer(&d, &prep).expect("basculer");
        let r = d.join(DOSSIER);

        // Tuile modifiée après la migration (un outil v1 a écrit dedans) : refus, rien n'est supprimé.
        let t = r.join(nom_tuile(3, 4));
        let original = fs::read(&t).expect("lire");
        fs::write(&t, png_gris(33, 33, png::BitDepth::Sixteen)).expect("modifier");
        let e = finir_migration(&d).expect_err("tuile modifiée");
        assert!(e.contains("t_003_004.png"), "{e}");
        assert_eq!(noms(&d, est_nom_tuile).len(), 100);
        fs::write(&t, &original).expect("remettre");

        // Tuile inconnue du journal (ajoutée après) : refus.
        let journal = r.join(FICHIER_JOURNAL);
        let texte = fs::read_to_string(&journal).expect("journal");
        let mut j: Journal = serde_json::from_str(&texte).expect("journal");
        j.tuiles.remove("t_009_009.png");
        ecrire_json(&journal, &j).expect("écrire");
        let e = finir_migration(&d).expect_err("tuile hors journal");
        assert!(e.contains("t_009_009.png"), "{e}");
        // Journal piégé : nom inconnu, empreinte invalide, champ inconnu.
        j.tuiles.insert("../t_000_000.png".into(), "0".repeat(64));
        ecrire_json(&journal, &j).expect("écrire");
        assert!(finir_migration(&d).is_err());
        fs::write(&journal, texte.replacen('{', "{\"pirate\": 1,", 1)).expect("écrire");
        assert!(finir_migration(&d).is_err());

        // Journal absent : refus, liste des tuiles en cause, rien n'est supprimé.
        fs::remove_file(&journal).expect("retirer");
        let e = finir_migration(&d).expect_err("journal absent");
        assert!(e.contains("journal") && e.contains("t_000_000.png"), "{e}");
        assert_eq!(noms(&d, est_nom_tuile).len(), 100);

        // Journal remis : la fin passe.
        fs::write(&journal, &texte).expect("remettre");
        assert_eq!(finir_migration(&d).expect("finir").tuiles_supprimees, 100);
        Carte::ouvrir(&d).expect("ouvrir v2");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn pages_piegees_refusees() {
        let mut c = carte_relief(VERSION_PAGES);
        let d = dossier_test("pieges");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let page = d.join(DOSSIER).join("page_01_00.png");
        let saine = fs::read(&page).expect("lire");
        let pieges: [(&str, Vec<u8>); 5] = [
            ("mauvaise taille", png_gris(64, 64, png::BitDepth::Sixteen)),
            (
                "taille d'une autre page",
                png_gris(257, 257, png::BitDepth::Sixteen),
            ),
            ("8 bits", png_gris(65, 257, png::BitDepth::Eight)),
            ("en-tête géant", png_geant(65_535, 65_535)),
            ("trop gros", vec![0u8; MAX_PAGE as usize + 1]),
        ];
        for (motif, octets) in pieges {
            fs::write(&page, &octets).expect("piéger");
            let debut = std::time::Instant::now();
            assert!(Carte::ouvrir(&d).is_err(), "{motif}");
            assert!(debut.elapsed().as_secs() < 10, "{motif} : refus immédiat attendu");
        }
        // Page absente.
        fs::remove_file(&page).expect("retirer");
        assert!(Carte::ouvrir(&d).is_err(), "page absente");
        fs::write(&page, &saine).expect("remettre");
        Carte::ouvrir(&d).expect("saine");
        // Tuile v1 dans une carte v2 (outil pas à jour) : refus qui nomme l'outil de migration.
        let tuile = d.join(DOSSIER).join(nom_tuile(0, 0));
        fs::write(&tuile, png_gris(33, 33, png::BitDepth::Sixteen)).expect("tuile");
        let e = Carte::ouvrir(&d).expect_err("mélange");
        assert!(e.contains("migrer_relief") && e.contains("--finir"), "{e}");
        fs::remove_file(&tuile).expect("retirer");
        // Fichiers inconnus ignorés (dont un reste d'écriture atomique).
        fs::write(d.join(DOSSIER).join("page_00_00.png.tmp"), b"x").expect("tmp");
        fs::write(d.join(DOSSIER).join("LISEZMOI.txt"), b"x").expect("txt");
        Carte::ouvrir(&d).expect("fichiers inconnus ignorés");
        let _ = fs::remove_dir_all(&d);
    }
}

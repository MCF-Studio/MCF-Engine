//! Niveaux de détail automatiques des modèles posés (E-41 b). Spec : `mcf/docs/rendu-lod-objets.md`, section
//! « LOD automatiques en cache ».
//!
//! - [`super::bati`] pose [`DemandeLod`] sur chaque maillage d'un modèle sans nœuds `…_LOD1` faits main.
//! - Un maillage source (un même `AssetId<Mesh>`, partagé par toutes les copies du modèle) est simplifié **une fois**,
//!   en tâche de fond, par `meshopt` ([`simplifier`]) : LOD1 à 50 % des triangles, LOD2 à 20 %. Le résultat va dans
//!   le cache sur disque ([`ReglagesLod::cache`]) : au lancement suivant, il est relu au lieu d'être recalculé.
//! - Chaque niveau devient un `Mesh` compacté ([`compacter`]), partagé par toutes les copies, posé en enfant de
//!   l'entité du LOD0 avec le même matériau. Les bandes de distance suivent la catégorie de l'objet et l'erreur du
//!   niveau à l'écran ([`debuts_niveaux`]).
//! - Le cache est **non fiable** : [`lire_cache`] vérifie tout (en-tête, version, tailles, chaque indice). Un fichier
//!   refusé est refait. Aucun code n'est lu du cache.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bevy::{
    camera::visibility::VisibilityRange,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use mcf_meteo::MateriauMeteo;
use sha2::{Digest, Sha256};

use crate::distances::ANGLE_PIXEL_REF;

use super::bati::portees_bandes;

/// Version de l'algorithme et du format du cache. La changer invalide tout le cache (clé et en-tête).
pub const VERSION_LOD: u32 = 4;
/// Sous ce nombre de triangles, un maillage n'a pas de LOD automatique (gain trop faible pour une entité de plus).
pub const MIN_TRIANGLES: usize = 256;
/// Part des triangles visée par niveau (LOD1, LOD2), comptée sur la source.
pub const CIBLES: [f32; 2] = [0.5, 0.2];
/// Erreur relative au plus (part de la taille du maillage) : meshopt s'arrête avant la cible s'il faut plus.
pub const ERREUR_MAX: f32 = 0.05;
/// Options de meshopt du rendu : `LockBorder` (bords fixes, pas de fente entre deux primitives d'un même modèle).
/// Essai sans option (version 2, E-41 b étape 2, 2026-12-10) refusé : erreur du LOD1 des immeubles × 50 (≈ 3 % de
/// leur taille), fenêtres et façades déformées sur la planche, moins de gain à l'écran (le LOD commence plus loin).
/// Version 3 = retour à `LockBorder`.
pub const OPTIONS: meshopt::SimplifyOptions = meshopt::SimplifyOptions::LockBorder;
/// Options du LOD2 seulement (version 4, E-41 b, essai unique) : `LockBorder | Permissive`, UV pondérées
/// ([`POIDS_UV`]) en plus des normales. `Permissive` effondre à travers les coutures d'attributs ; le poids des UV
/// limite l'étirement des textures. Le LOD1 garde [`OPTIONS`].
pub const OPTIONS_LOD2: meshopt::SimplifyOptions =
    meshopt::SimplifyOptions::LockBorder.union(meshopt::SimplifyOptions::Permissive);
/// Poids des normales dans l'erreur de meshopt (les trois composantes).
pub const POIDS_NORMALE: f32 = 0.5;
/// Poids des UV dans l'erreur de meshopt (LOD2, [`OPTIONS_LOD2`], et diagnostic « permissif »).
pub const POIDS_UV: f32 = 0.5;
/// Un niveau qui ne retire pas au moins cette part des triangles du niveau précédent est abandonné.
pub const GAIN_MIN: f32 = 0.15;
/// Pixels d'erreur à l'écran de référence tolérés au début d'un niveau.
pub const PIXELS_ERREUR: f32 = 1.0;
/// Écart minimal (m) entre le début de deux niveaux.
const ECART_MIN_M: f32 = 1.0;
/// Portée d'un niveau forcé (planche) : toute la carte.
const PORTEE_FORCEE_M: f32 = 100_000.0;
/// En-tête des fichiers du cache.
const MAGIE: &[u8; 8] = b"MCFLOD\0\0";

/// Un niveau simplifié : indices dans la numérotation des sommets de la source, erreur géométrique (m, repère du
/// maillage, échelle 1).
#[derive(Debug, Clone, PartialEq)]
pub struct NiveauSimplifie {
    /// Indices (triangles), dans la numérotation de la source.
    pub indices: Vec<u32>,
    /// Erreur géométrique (m, repère du maillage).
    pub erreur_m: f32,
}

/// Réglages des LOD automatiques (hôte : jeu, `voir_monde`). Lus à chaque nouvelle demande : un changement ne
/// refait pas les modèles déjà posés.
#[derive(Resource, Debug, Clone)]
pub struct ReglagesLod {
    /// `false` : aucun LOD automatique (mesure « avant »).
    pub actif: bool,
    /// Dossier du cache (`<cache>/lod/*.lod`). `None` : pas de cache, calcul à chaque lancement.
    pub cache: Option<PathBuf>,
    /// Planche de contrôle : chaque maillage montre seulement ce niveau (ou le plus haut qu'il a en dessous), à
    /// toute distance.
    pub forcer: Option<u8>,
}

impl Default for ReglagesLod {
    fn default() -> Self {
        Self {
            actif: true,
            cache: None,
            forcer: None,
        }
    }
}

/// Demande de LOD d'un maillage de modèle, posée quand la scène du modèle est prête ; retirée quand les niveaux sont
/// posés (ou qu'il n'y en a pas).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct DemandeLod {
    /// Seuils de la catégorie de l'objet (début du LOD1 et du LOD2, m).
    pub seuils: [f32; 2],
    /// Fin de l'affichage de l'objet (m).
    pub fin: f32,
    /// Fondu de sortie (m, avant la fin).
    pub fondu: f32,
    /// Échelle du maillage dans le monde (plus grand facteur) : convertit l'erreur du niveau en mètres du monde.
    pub echelle: f32,
}

/// Entité d'un niveau automatique `n` (1 ou 2), enfant de l'entité du LOD0.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct NiveauLodAuto(pub u8);

/// Niveaux prêts d'un maillage source : maillage compacté et erreur (m, échelle 1) de chaque niveau gardé.
type Niveaux = Arc<Vec<(Handle<Mesh>, f32)>>;

/// Résultat d'une tâche : niveaux, lus dans le cache ou non, durée de la tâche.
struct Resultat {
    niveaux: Vec<NiveauSimplifie>,
    depuis_cache: bool,
    duree: Duration,
}

/// État des LOD automatiques (diagnostic : `voir_monde`).
#[derive(Resource, Default)]
pub struct LodAuto {
    /// Maillages sources traités : `None` = pas de LOD (inéligible ou sans gain).
    prets: HashMap<AssetId<Mesh>, Option<Niveaux>>,
    taches: Vec<(AssetId<Mesh>, Task<Resultat>)>,
    /// Entités qui attendent encore leurs niveaux (après le dernier passage).
    attente: usize,
    debut: Option<Instant>,
    fin: Option<Instant>,
    nb_cache: usize,
    nb_calcules: usize,
    nb_sans_lod: usize,
    duree_taches: Duration,
    /// Triangles des sources simplifiées, et de leurs niveaux 1 et 2.
    triangles: [u64; 3],
}

impl LodAuto {
    /// Plus rien en cours : ni tâche, ni entité en attente.
    pub fn pret(&self) -> bool {
        self.taches.is_empty() && self.attente == 0
    }

    /// Maillages sources vus (avec ou sans LOD) : relevé `voir_monde --diag-lod`.
    pub fn sources(&self) -> impl Iterator<Item = AssetId<Mesh>> + '_ {
        self.prets.keys().copied()
    }

    /// Instant de la première tâche lancée.
    pub fn debut(&self) -> Option<Instant> {
        self.debut
    }

    /// Instant du dernier résultat reçu.
    pub fn fin(&self) -> Option<Instant> {
        self.fin
    }

    /// Relevé lisible (mesures E-41 b) : sources, cache, temps, triangles.
    pub fn bilan(&self) -> String {
        let duree = match (self.debut, self.fin) {
            (Some(d), Some(f)) => format!("{:.2} s", f.duration_since(d).as_secs_f64()),
            _ => "n/d".to_owned(),
        };
        format!(
            "LOD auto : {} sources ({} du cache, {} calculées, {} sans LOD), {} en cours, {} en attente ; de la 1re \
             demande au dernier résultat : {duree} ; tâches cumulées {:.2} s ; triangles des sources simplifiées {} → \
             LOD1 {} / LOD2 {}",
            self.prets.len(),
            self.nb_cache,
            self.nb_calcules,
            self.nb_sans_lod,
            self.taches.len(),
            self.attente,
            self.duree_taches.as_secs_f64(),
            self.triangles[0],
            self.triangles[1],
            self.triangles[2],
        )
    }
}

/// LOD automatiques des modèles ([`DemandeLod`]). [`super::McfBatiPlugin`] l'ajoute.
pub struct McfLodAutoPlugin;

impl Plugin for McfLodAutoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ReglagesLod>()
            .init_resource::<LodAuto>()
            .add_systems(Update, poser_lods);
    }
}

// --- Calcul (sans Bevy ECS : testé seul)

/// Données d'un maillage source utiles à la simplification.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    /// Positions des sommets.
    pub positions: Vec<[f32; 3]>,
    /// Normales (même nombre que les positions), si le maillage en a.
    pub normales: Option<Vec<[f32; 3]>>,
    /// UV (canal 0, même nombre que les positions), si le maillage en a.
    pub uvs: Option<Vec<[f32; 2]>>,
    /// Indices des triangles.
    pub indices: Vec<u32>,
}

impl Source {
    /// Source d'un `Mesh` : liste de triangles indexée, positions `f32 × 3`, sans morph ni squelette, au moins
    /// [`MIN_TRIANGLES`] triangles. `None` : pas de LOD automatique pour ce maillage.
    pub fn du_maillage(m: &Mesh) -> Option<Self> {
        if m.primitive_topology() != PrimitiveTopology::TriangleList
            || m.try_has_morph_targets().ok()?
            || m.try_attribute_option(Mesh::ATTRIBUTE_JOINT_INDEX)
                .ok()?
                .is_some()
        {
            return None;
        }
        let Some(VertexAttributeValues::Float32x3(positions)) =
            m.try_attribute_option(Mesh::ATTRIBUTE_POSITION).ok()?
        else {
            return None;
        };
        let normales = match m.try_attribute_option(Mesh::ATTRIBUTE_NORMAL).ok()? {
            Some(VertexAttributeValues::Float32x3(n)) if n.len() == positions.len() => Some(n.clone()),
            _ => None,
        };
        let uvs = match m.try_attribute_option(Mesh::ATTRIBUTE_UV_0).ok()? {
            Some(VertexAttributeValues::Float32x2(u)) if u.len() == positions.len() => Some(u.clone()),
            _ => None,
        };
        let indices: Vec<u32> = m
            .try_indices_option()
            .ok()??
            .iter()
            .map(|i| u32::try_from(i).ok())
            .collect::<Option<_>>()?;
        let n = positions.len();
        if indices.len() < MIN_TRIANGLES * 3
            || !indices.len().is_multiple_of(3)
            || indices.iter().any(|&i| i as usize >= n)
        {
            return None;
        }
        Some(Self {
            positions: positions.clone(),
            normales,
            uvs,
            indices,
        })
    }

    /// Clé du cache : SHA-256 de la version, des réglages et des données de la source (hexadécimal).
    pub fn cle(&self) -> String {
        let mut h = Sha256::new();
        h.update(b"mcf-lod");
        h.update(VERSION_LOD.to_le_bytes());
        for r in [
            CIBLES[0],
            CIBLES[1],
            ERREUR_MAX,
            POIDS_NORMALE,
            POIDS_UV,
            GAIN_MIN,
        ] {
            h.update(r.to_le_bytes());
        }
        h.update(OPTIONS.bits().to_le_bytes());
        h.update(OPTIONS_LOD2.bits().to_le_bytes());
        h.update((self.positions.len() as u64).to_le_bytes());
        fn vider(h: &mut Sha256, tampon: &mut Vec<u8>, force: bool) {
            if force || tampon.len() >= (1 << 16) - 16 {
                h.update(&tampon[..]);
                tampon.clear();
            }
        }
        let mut tampon = Vec::with_capacity(1 << 16);
        for p in &self.positions {
            for c in p {
                tampon.extend_from_slice(&c.to_le_bytes());
            }
            vider(&mut h, &mut tampon, false);
        }
        vider(&mut h, &mut tampon, true);
        h.update([u8::from(self.normales.is_some())]);
        for n in self.normales.iter().flatten() {
            for c in n {
                tampon.extend_from_slice(&c.to_le_bytes());
            }
            vider(&mut h, &mut tampon, false);
        }
        vider(&mut h, &mut tampon, true);
        h.update([u8::from(self.uvs.is_some())]);
        for u in self.uvs.iter().flatten() {
            for c in u {
                tampon.extend_from_slice(&c.to_le_bytes());
            }
            vider(&mut h, &mut tampon, false);
        }
        vider(&mut h, &mut tampon, true);
        h.update((self.indices.len() as u64).to_le_bytes());
        for i in &self.indices {
            tampon.extend_from_slice(&i.to_le_bytes());
            vider(&mut h, &mut tampon, false);
        }
        vider(&mut h, &mut tampon, true);
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// Simplifie la source : LOD1 puis LOD2 ([`CIBLES`], depuis la source). LOD1 : options [`OPTIONS`], normales
/// pondérées. LOD2 : options [`OPTIONS_LOD2`], normales et UV pondérées. Un niveau vide, ou qui ne gagne pas
/// [`GAIN_MIN`] sur le précédent, arrête la liste.
pub fn simplifier(s: &Source) -> Vec<NiveauSimplifie> {
    let n = s.positions.len();
    if n == 0 || s.indices.is_empty() {
        return Vec::new();
    }
    let echelle = meshopt::simplify_scale_decoder(&s.positions);
    let mut niveaux = Vec::new();
    let mut precedent = s.indices.len();
    for (k, part) in CIBLES.into_iter().enumerate() {
        let (uvs, options) = if k == 0 {
            (None, OPTIONS)
        } else {
            (s.uvs.as_deref(), OPTIONS_LOD2)
        };
        let (indices, erreur) = un_niveau(s, uvs, cible_indices(s, part), ERREUR_MAX, options);
        let assez = (indices.len() as f32) <= (1.0 - GAIN_MIN) * precedent as f32;
        if indices.is_empty() || !indices.len().is_multiple_of(3) || !assez {
            break;
        }
        precedent = indices.len();
        niveaux.push(NiveauSimplifie {
            indices,
            erreur_m: (erreur * echelle).max(0.0),
        });
    }
    niveaux
}

/// Nombre d'indices visé pour la part `part` des triangles de la source.
fn cible_indices(s: &Source, part: f32) -> usize {
    ((s.indices.len() / 3) as f32 * part) as usize * 3
}

/// Un appel de meshopt depuis la source : indices obtenus et erreur relative (part de la taille du maillage).
/// Attributs pondérés : normales ([`POIDS_NORMALE`]) et, si `uvs` est donné (LOD2, diagnostic), UV ([`POIDS_UV`]).
fn un_niveau(
    s: &Source,
    uvs: Option<&[[f32; 2]]>,
    cible: usize,
    erreur_max: f32,
    options: meshopt::SimplifyOptions,
) -> (Vec<u32>, f32) {
    let verrous = vec![false; s.positions.len()];
    let mut erreur = 0.0f32;
    let uvs = uvs.filter(|u| u.len() == s.positions.len());
    let mut poids: Vec<f32> = Vec::new();
    if s.normales.is_some() {
        poids.extend([POIDS_NORMALE; 3]);
    }
    if uvs.is_some() {
        poids.extend([POIDS_UV; 2]);
    }
    let indices = if poids.is_empty() {
        meshopt::simplify_with_locks_decoder(
            &s.indices,
            &s.positions,
            &verrous,
            cible,
            erreur_max,
            options,
            Some(&mut erreur),
        )
    } else {
        let mut attributs: Vec<f32> = Vec::with_capacity(s.positions.len() * poids.len());
        for k in 0..s.positions.len() {
            if let Some(n) = &s.normales {
                attributs.extend(n[k]);
            }
            if let Some(u) = uvs {
                attributs.extend(u[k]);
            }
        }
        meshopt::simplify_with_attributes_and_locks_decoder(
            &s.indices,
            &s.positions,
            &attributs,
            &poids,
            poids.len() * std::mem::size_of::<f32>(),
            &verrous,
            cible,
            erreur_max,
            options,
            Some(&mut erreur),
        )
    };
    (indices, erreur)
}

// --- Diagnostic (E-41 b, sans effet sur le rendu)

/// Pourquoi un maillage n'a pas de LOD automatique avant toute simplification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refus {
    /// Pas une liste de triangles.
    Topologie,
    /// Cibles de morphose.
    Morph,
    /// Maillage à squelette.
    Squelette,
    /// Positions absentes ou pas en `f32 × 3`.
    Positions,
    /// Indices absents, hors des sommets, ou pas multiple de 3.
    Indices,
    /// Moins de [`MIN_TRIANGLES`] triangles.
    Petit,
}

impl Refus {
    /// Nom court (colonne du relevé).
    pub fn nom(self) -> &'static str {
        match self {
            Refus::Topologie => "topologie",
            Refus::Morph => "morph",
            Refus::Squelette => "squelette",
            Refus::Positions => "positions",
            Refus::Indices => "indices",
            Refus::Petit => "petit",
        }
    }
}

/// Pourquoi meshopt s'est arrêté avant la cible d'un niveau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arret {
    /// Cible de triangles atteinte.
    Cible,
    /// Plafond d'erreur ([`ERREUR_MAX`]) : sans lui, la cible est atteinte.
    Erreur,
    /// Topologie (bords verrouillés, coutures d'attributs) : même sans plafond d'erreur, la cible n'est pas atteinte.
    Topologie,
}

impl Arret {
    /// Nom court (colonne du relevé).
    pub fn nom(self) -> &'static str {
        match self {
            Arret::Cible => "cible",
            Arret::Erreur => "erreur",
            Arret::Topologie => "topologie",
        }
    }
}

/// Diagnostic d'un niveau, calculé depuis la source (sans la coupe [`GAIN_MIN`] en chaîne).
#[derive(Debug, Clone, PartialEq)]
pub struct DiagNiveau {
    /// Triangles visés.
    pub cible: usize,
    /// Triangles obtenus avec les réglages du rendu.
    pub triangles: usize,
    /// Erreur relative obtenue (part de la taille du maillage).
    pub erreur: f32,
    /// Raison de l'arrêt.
    pub arret: Arret,
    /// Triangles obtenus sans plafond d'erreur ([`OPTIONS`]).
    pub sans_plafond: usize,
    /// Triangles obtenus avec `LockBorder` (réglage de la version 1, même plafond d'erreur).
    pub verrou: usize,
    /// Triangles obtenus avec [`OPTIONS`] plus `Permissive` (effondrement à travers les coutures d'attributs), UV
    /// pondérées ([`POIDS_UV`]) en plus des normales.
    pub permissif: usize,
}

/// Topologie d'un maillage, sommets soudés par position exacte (comme meshopt).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiagTopologie {
    /// Positions distinctes.
    pub sommets_soudes: usize,
    /// Arêtes d'un seul triangle (bord). 0 : maillage fermé.
    pub aretes_bord: usize,
    /// Arêtes de plus de deux triangles.
    pub aretes_non_manifold: usize,
    /// Positions sur une arête de bord.
    pub sommets_bord: usize,
    /// Positions portées par plusieurs sommets (couture de normales ou d'UV).
    pub sommets_couture: usize,
}

/// Diagnostic d'un maillage : pourquoi il a (ou n'a pas) des LOD automatiques.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagLod {
    /// Sommets du maillage.
    pub sommets: usize,
    /// Triangles du maillage (0 si les indices manquent).
    pub triangles: usize,
    /// Refus avant simplification.
    pub refus: Option<Refus>,
    /// Topologie (si positions et indices sont lisibles).
    pub topologie: Option<DiagTopologie>,
    /// Niveaux 1 et 2 (maillages éligibles seulement).
    pub niveaux: Vec<DiagNiveau>,
    /// Niveaux gardés par [`simplifier`] (coupe [`GAIN_MIN`] comprise) : ce que le rendu montre.
    pub gardes: usize,
}

/// Topologie d'une liste de triangles (positions soudées).
pub fn topologie(positions: &[[f32; 3]], indices: &[u32]) -> DiagTopologie {
    let mut ids: HashMap<[u32; 3], u32> = HashMap::new();
    let mut porteurs: Vec<u32> = Vec::new();
    let soude: Vec<u32> = positions
        .iter()
        .map(|p| {
            let cle = p.map(f32::to_bits);
            let suivant = ids.len() as u32;
            let id = *ids.entry(cle).or_insert(suivant);
            if id as usize == porteurs.len() {
                porteurs.push(0);
            }
            porteurs[id as usize] += 1;
            id
        })
        .collect();
    let mut aretes: HashMap<(u32, u32), u32> = HashMap::new();
    for t in indices.as_chunks::<3>().0 {
        let [a, b, c] = [0, 1, 2].map(|k| soude.get(t[k] as usize).copied().unwrap_or(u32::MAX));
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if u != v && u != u32::MAX && v != u32::MAX {
                *aretes.entry((u.min(v), u.max(v))).or_default() += 1;
            }
        }
    }
    let mut sur_bord = vec![false; porteurs.len()];
    let mut d = DiagTopologie {
        sommets_soudes: porteurs.len(),
        sommets_couture: porteurs.iter().filter(|&&n| n > 1).count(),
        ..default()
    };
    for (&(u, v), &n) in &aretes {
        if n == 1 {
            d.aretes_bord += 1;
            sur_bord[u as usize] = true;
            sur_bord[v as usize] = true;
        } else if n > 2 {
            d.aretes_non_manifold += 1;
        }
    }
    d.sommets_bord = sur_bord.iter().filter(|&&b| b).count();
    d
}

/// Diagnostic d'un maillage (relevé `voir_monde --diag-lod`). Refait les appels de meshopt du rendu, plus deux
/// variantes (sans plafond d'erreur, avec `LockBorder`, `Permissive`) pour nommer la cause d'un arrêt. Aucun effet sur le rendu.
pub fn diagnostiquer(m: &Mesh) -> DiagLod {
    let sommets = m.count_vertices();
    let indices: Option<Vec<u32>> = m
        .try_indices_option()
        .ok()
        .flatten()
        .and_then(|i| i.iter().map(|x| u32::try_from(x).ok()).collect());
    let mut d = DiagLod {
        sommets,
        triangles: indices.as_ref().map_or(0, |i| i.len() / 3),
        refus: None,
        topologie: None,
        niveaux: Vec::new(),
        gardes: 0,
    };
    let positions = match m.try_attribute_option(Mesh::ATTRIBUTE_POSITION) {
        Ok(Some(VertexAttributeValues::Float32x3(p))) => Some(p),
        _ => None,
    };
    if let (Some(p), Some(i)) = (positions, &indices)
        && i.iter().all(|&x| (x as usize) < p.len())
    {
        d.topologie = Some(topologie(p, i));
    }
    let source = Source::du_maillage(m);
    d.refus = match &source {
        Some(_) => None,
        None if m.primitive_topology() != PrimitiveTopology::TriangleList => Some(Refus::Topologie),
        None if m.try_has_morph_targets().unwrap_or(false) => Some(Refus::Morph),
        None if matches!(m.try_attribute_option(Mesh::ATTRIBUTE_JOINT_INDEX), Ok(Some(_))) => {
            Some(Refus::Squelette)
        }
        None if positions.is_none() => Some(Refus::Positions),
        None if d.topologie.is_none() || indices.as_ref().is_none_or(|i| !i.len().is_multiple_of(3)) => {
            Some(Refus::Indices)
        }
        None => Some(Refus::Petit),
    };
    let Some(s) = source else {
        return d;
    };
    for part in CIBLES {
        let cible = cible_indices(&s, part);
        let (obtenus, erreur) = un_niveau(&s, None, cible, ERREUR_MAX, OPTIONS);
        let (libre, _) = un_niveau(&s, None, cible, f32::MAX, OPTIONS);
        let (verrou, _) = un_niveau(&s, None, cible, ERREUR_MAX, meshopt::SimplifyOptions::LockBorder);
        let (permissif, _) = un_niveau(
            &s,
            s.uvs.as_deref(),
            cible,
            ERREUR_MAX,
            OPTIONS | meshopt::SimplifyOptions::Permissive,
        );
        let arret = if obtenus.len() <= cible {
            Arret::Cible
        } else if libre.len() <= cible {
            Arret::Erreur
        } else {
            Arret::Topologie
        };
        d.niveaux.push(DiagNiveau {
            cible: cible / 3,
            triangles: obtenus.len() / 3,
            erreur,
            arret,
            sans_plafond: libre.len() / 3,
            verrou: verrou.len() / 3,
            permissif: permissif.len() / 3,
        });
    }
    d.gardes = simplifier(&s).len();
    d
}

/// En-tête des lignes de [`DiagLod::ligne`] (séparateur : tabulation).
pub const ENTETE_DIAG: &str = "sommets\ttriangles\trefus\tsoudes\taretes_bord\tsommets_bord\tpart_bord\tcouture\t\
    part_couture\tnon_manifold\tgardes\tlod1_cible\tlod1_tri\tlod1_err\tlod1_arret\tlod1_sans_plafond\t\
    lod1_verrou\tlod1_permissif\tlod2_cible\tlod2_tri\tlod2_err\tlod2_arret\tlod2_sans_plafond\tlod2_verrou\t\
    lod2_permissif";

impl DiagLod {
    /// Une ligne du relevé (colonnes de [`ENTETE_DIAG`]).
    pub fn ligne(&self) -> String {
        let mut c = vec![
            self.sommets.to_string(),
            self.triangles.to_string(),
            self.refus.map_or("-", Refus::nom).to_owned(),
        ];
        match &self.topologie {
            Some(t) => {
                let part = |n: usize| format!("{:.3}", n as f32 / t.sommets_soudes.max(1) as f32);
                c.extend([
                    t.sommets_soudes.to_string(),
                    t.aretes_bord.to_string(),
                    t.sommets_bord.to_string(),
                    part(t.sommets_bord),
                    t.sommets_couture.to_string(),
                    part(t.sommets_couture),
                    t.aretes_non_manifold.to_string(),
                ]);
            }
            None => c.extend(std::iter::repeat_n("-".to_owned(), 7)),
        }
        c.push(self.gardes.to_string());
        for k in 0..CIBLES.len() {
            match self.niveaux.get(k) {
                Some(n) => c.extend([
                    n.cible.to_string(),
                    n.triangles.to_string(),
                    format!("{:.4}", n.erreur),
                    n.arret.nom().to_owned(),
                    n.sans_plafond.to_string(),
                    n.verrou.to_string(),
                    n.permissif.to_string(),
                ]),
                None => c.extend(std::iter::repeat_n("-".to_owned(), 7)),
            }
        }
        c.join("\t")
    }
}

/// Octets d'un fichier du cache : en-tête, puis par niveau l'erreur, le nombre d'indices et les indices (petit-boutiste).
pub fn ecrire_cache(nb_sommets: usize, nb_indices: usize, niveaux: &[NiveauSimplifie]) -> Vec<u8> {
    let mut o = Vec::with_capacity(28 + niveaux.iter().map(|n| 8 + 4 * n.indices.len()).sum::<usize>());
    o.extend_from_slice(MAGIE);
    for v in [
        VERSION_LOD,
        nb_sommets as u32,
        nb_indices as u32,
        niveaux.len() as u32,
    ] {
        o.extend_from_slice(&v.to_le_bytes());
    }
    for n in niveaux {
        o.extend_from_slice(&n.erreur_m.to_le_bytes());
        o.extend_from_slice(&(n.indices.len() as u32).to_le_bytes());
        for i in &n.indices {
            o.extend_from_slice(&i.to_le_bytes());
        }
    }
    o
}

/// Relit un fichier du cache **non fiable** pour une source de `nb_sommets` sommets et `nb_indices` indices. `None`
/// au moindre écart : en-tête, version, tailles de la source, nombre de niveaux (au plus 2), indices (multiple de 3,
/// pas plus que la source, chaque indice sous `nb_sommets`), erreur (finie, positive), octets en trop ou manquants.
pub fn lire_cache(octets: &[u8], nb_sommets: usize, nb_indices: usize) -> Option<Vec<NiveauSimplifie>> {
    fn u32_suivant(r: &mut &[u8]) -> Option<u32> {
        let (t, reste) = r.split_first_chunk::<4>()?;
        *r = reste;
        Some(u32::from_le_bytes(*t))
    }
    let mut r = octets.strip_prefix(MAGIE.as_slice())?;
    let version = u32_suivant(&mut r)?;
    let sommets = u32_suivant(&mut r)? as usize;
    let indices = u32_suivant(&mut r)? as usize;
    let nb = u32_suivant(&mut r)? as usize;
    if version != VERSION_LOD || sommets != nb_sommets || indices != nb_indices || nb > CIBLES.len() {
        return None;
    }
    let mut niveaux = Vec::with_capacity(nb);
    for _ in 0..nb {
        let erreur_m = f32::from_bits(u32_suivant(&mut r)?);
        let compte = u32_suivant(&mut r)? as usize;
        if !(erreur_m.is_finite() && erreur_m >= 0.0)
            || compte == 0
            || !compte.is_multiple_of(3)
            || compte > nb_indices
            || r.len() < compte * 4
        {
            return None;
        }
        let (donnees, reste) = r.split_at(compte * 4);
        r = reste;
        let indices: Vec<u32> = donnees
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect();
        if indices.iter().any(|&i| i as usize >= nb_sommets) {
            return None;
        }
        niveaux.push(NiveauSimplifie { indices, erreur_m });
    }
    r.is_empty().then_some(niveaux)
}

/// Chemin du fichier du cache d'une clé.
fn fichier_cache(dossier: &Path, cle: &str) -> PathBuf {
    dossier.join("lod").join(format!("{cle}.lod"))
}

/// Écrit `octets` dans `chemin` par un fichier temporaire renommé : deux instances qui écrivent en même temps ne
/// laissent jamais un fichier coupé.
fn ecrire_atomique(chemin: &Path, octets: &[u8]) -> std::io::Result<()> {
    static COMPTEUR: AtomicU64 = AtomicU64::new(0);
    if let Some(d) = chemin.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = chemin.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        COMPTEUR.fetch_add(1, Ordering::Relaxed)
    ));
    let res = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(octets)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, chemin)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Tâche d'une source : cache relu s'il est valide, sinon simplification puis écriture du cache.
fn traiter(source: Source, cache: Option<PathBuf>) -> Resultat {
    let debut = Instant::now();
    let fichier = cache.as_deref().map(|d| fichier_cache(d, &source.cle()));
    let (nb_s, nb_i) = (source.positions.len(), source.indices.len());
    if let Some(f) = &fichier
        && let Ok(octets) = std::fs::read(f)
    {
        match lire_cache(&octets, nb_s, nb_i) {
            Some(niveaux) => {
                return Resultat {
                    niveaux,
                    depuis_cache: true,
                    duree: debut.elapsed(),
                };
            }
            None => warn!("LOD : fichier du cache refusé, refait : {}", f.display()),
        }
    }
    let niveaux = simplifier(&source);
    if let Some(f) = &fichier
        && let Err(e) = ecrire_atomique(f, &ecrire_cache(nb_s, nb_i, &niveaux))
    {
        warn!("LOD : cache non écrit ({}) : {e}", f.display());
    }
    Resultat {
        niveaux,
        depuis_cache: false,
        duree: debut.elapsed(),
    }
}

/// Maillage d'un niveau : la source, réduite aux sommets que `indices` utilise (dans l'ordre de leur première
/// apparition), tous attributs compris. `None` : données de la source plus accessibles, ou indice hors des sommets.
pub fn compacter(source: &Mesh, indices: &[u32]) -> Option<Mesh> {
    let n = source.count_vertices();
    let mut nouveau = vec![u32::MAX; n];
    let mut gardes = Vec::new();
    let mut idx = Vec::with_capacity(indices.len());
    for &i in indices {
        let slot = nouveau.get_mut(i as usize)?;
        if *slot == u32::MAX {
            *slot = gardes.len() as u32;
            gardes.push(i);
        }
        idx.push(*slot);
    }
    let mut m = source.clone();
    // Sommets « dupliqués » dans l'ordre de `gardes` : chaque attribut devient `valeurs[gardes[k]]`.
    m.try_insert_indices(Indices::U32(gardes)).ok()?;
    m.try_duplicate_vertices().ok()?;
    m.try_insert_indices(Indices::U32(idx)).ok()?;
    Some(m)
}

/// Débuts (m) des niveaux automatiques gardés : pour le niveau `k`, le plus grand de son seuil de catégorie, de la
/// distance où son erreur (× `echelle`) fait [`PIXELS_ERREUR`] pixel à l'écran de référence, et du début précédent
/// plus [`ECART_MIN_M`]. La liste s'arrête au premier niveau qui commencerait dans le fondu de sortie.
pub fn debuts_niveaux(seuils: [f32; 2], erreurs_m: &[f32], echelle: f32, fin: f32, fondu: f32) -> Vec<f32> {
    let mut debuts: Vec<f32> = Vec::new();
    for (k, e) in erreurs_m.iter().enumerate().take(seuils.len()) {
        let ecran = (e * echelle.abs()) / (PIXELS_ERREUR * ANGLE_PIXEL_REF);
        let avant = debuts.last().map_or(0.0, |d| d + ECART_MIN_M);
        let d = seuils[k].max(ecran).max(avant);
        if !d.is_finite() || d >= fin - fondu {
            break;
        }
        debuts.push(d);
    }
    debuts
}

/// Bandes `[début, fin[` des niveaux 0..=n : 0, puis les débuts, jusqu'à `fin`.
fn bandes_auto(debuts: &[f32], fin: f32) -> Vec<(f32, f32)> {
    let mut bornes = vec![0.0];
    bornes.extend_from_slice(debuts);
    (0..bornes.len())
        .map(|k| (bornes[k], bornes.get(k + 1).copied().unwrap_or(fin)))
        .collect()
}

// --- Système

/// Résultats des tâches → maillages des niveaux ; puis pose des niveaux sur les entités qui les attendent.
fn poser_lods(
    mut commands: Commands,
    demandes: Query<(
        Entity,
        &Mesh3d,
        &DemandeLod,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&MeshMaterial3d<MateriauMeteo>>,
    )>,
    mut meshes: ResMut<Assets<Mesh>>,
    reglages: Res<ReglagesLod>,
    mut etat: ResMut<LodAuto>,
) {
    let etat = &mut *etat;
    // 1. Tâches finies.
    let mut finies = Vec::new();
    etat.taches.retain_mut(|(id, tache)| match check_ready(tache) {
        Some(r) => {
            finies.push((*id, r));
            false
        }
        None => true,
    });
    for (id, r) in finies {
        etat.fin = Some(Instant::now());
        etat.duree_taches += r.duree;
        if r.depuis_cache {
            etat.nb_cache += 1;
        } else {
            etat.nb_calcules += 1;
        }
        // Maillages compactés (la source est empruntée jusqu'ici seulement), puis ajoutés aux assets.
        let (tri_source, faits): (usize, Vec<(Mesh, f32, usize)>) = match meshes.get(id) {
            Some(source) => (
                source
                    .try_indices_option()
                    .ok()
                    .flatten()
                    .map_or(0, |i| i.len() / 3),
                r.niveaux
                    .iter()
                    .filter_map(|n| Some((compacter(source, &n.indices)?, n.erreur_m, n.indices.len() / 3)))
                    .collect(),
            ),
            None => (0, Vec::new()),
        };
        if !faits.is_empty() {
            etat.triangles[0] += tri_source as u64;
        }
        let mut niveaux = Vec::with_capacity(faits.len());
        for (k, (m, e, t)) in faits.into_iter().enumerate() {
            etat.triangles[k + 1] += t as u64;
            niveaux.push((meshes.add(m), e));
        }
        if niveaux.is_empty() {
            etat.nb_sans_lod += 1;
            etat.prets.insert(id, None);
        } else {
            etat.prets.insert(id, Some(Arc::new(niveaux)));
        }
    }

    // 2. Entités en attente.
    let mut attente = 0;
    for (e, mesh, demande, standard, meteo) in &demandes {
        let id = mesh.0.id();
        let Some(pret) = etat.prets.get(&id) else {
            attente += 1;
            if etat.taches.iter().any(|(t, _)| *t == id) {
                continue;
            }
            let source = reglages
                .actif
                .then(|| meshes.get(id).and_then(Source::du_maillage))
                .flatten();
            match source {
                Some(s) => {
                    etat.debut.get_or_insert_with(Instant::now);
                    let cache = reglages.cache.clone();
                    let tache = AsyncComputeTaskPool::get().spawn(async move { traiter(s, cache) });
                    etat.taches.push((id, tache));
                }
                // Inéligible, ou maillage pas encore chargé (alors repris à l'image suivante).
                None if meshes.get(id).is_some() || !reglages.actif => {
                    etat.prets.insert(id, None);
                    attente -= 1;
                    commands.entity(e).try_remove::<DemandeLod>();
                }
                None => {}
            }
            continue;
        };
        commands.entity(e).try_remove::<DemandeLod>();
        let Some(niveaux) = pret else {
            continue;
        };
        let erreurs: Vec<f32> = niveaux.iter().map(|(_, err)| *err).collect();
        let debuts = debuts_niveaux(
            demande.seuils,
            &erreurs,
            demande.echelle,
            demande.fin,
            demande.fondu,
        );
        let portees = portees_bandes(&bandes_auto(&debuts, demande.fin), demande.fondu);
        // Planche : seulement le niveau demandé (ou le plus haut en dessous), à toute distance.
        let force = reglages.forcer.map(|n| usize::from(n).min(niveaux.len()));
        let portee = |k: usize| -> Option<VisibilityRange> {
            match force {
                Some(f) => (f == k).then(|| VisibilityRange::abrupt(0.0, PORTEE_FORCEE_M)),
                None => portees.get(k).cloned(),
            }
        };
        // LOD0 caché (planche d'un autre niveau) : portée jamais atteinte. Pas `Visibility::Hidden`, qui cacherait
        // aussi les niveaux, ses enfants.
        let p0 = portee(0).unwrap_or_else(|| VisibilityRange::abrupt(PORTEE_FORCEE_M, 2.0 * PORTEE_FORCEE_M));
        commands.entity(e).try_insert(p0);
        for (k, (m, _)) in niveaux.iter().enumerate() {
            let Some(p) = portee(k + 1) else {
                continue;
            };
            let mut enfant = commands.spawn((
                NiveauLodAuto(k as u8 + 1),
                Mesh3d(m.clone()),
                Transform::IDENTITY,
                p,
                ChildOf(e),
            ));
            if let Some(mat) = meteo {
                enfant.insert(mat.clone());
            } else if let Some(mat) = standard {
                // Converti en matériau météo par mcf_meteo (l'objet porte `ObjetMeteo`), comme le LOD0.
                enfant.insert(mat.clone());
            }
        }
    }
    etat.attente = attente;
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::math::ops;

    /// Grille plane de `c × c` carrés (2 triangles chacun), normales vers +Y.
    fn grille(c: u32) -> Source {
        let mut positions = Vec::new();
        for z in 0..=c {
            for x in 0..=c {
                positions.push([x as f32, 0.0, z as f32]);
            }
        }
        let mut indices = Vec::new();
        for z in 0..c {
            for x in 0..c {
                let a = z * (c + 1) + x;
                let (b, d, e) = (a + 1, a + c + 1, a + c + 2);
                indices.extend_from_slice(&[a, d, b, b, d, e]);
            }
        }
        Source {
            normales: Some(vec![[0.0, 1.0, 0.0]; positions.len()]),
            uvs: Some(
                positions
                    .iter()
                    .map(|p| [p[0] / c as f32, p[2] / c as f32])
                    .collect(),
            ),
            positions,
            indices,
        }
    }

    /// Sphère UV (relief : la simplification a une erreur non nulle).
    fn sphere(anneaux: u32, secteurs: u32) -> Source {
        let mut positions = Vec::new();
        for i in 0..=anneaux {
            let phi = std::f32::consts::PI * i as f32 / anneaux as f32;
            for j in 0..=secteurs {
                let theta = std::f32::consts::TAU * j as f32 / secteurs as f32;
                let (sp, cp) = (ops::sin(phi), ops::cos(phi));
                positions.push([sp * ops::cos(theta), cp, sp * ops::sin(theta)]);
            }
        }
        let mut indices = Vec::new();
        for i in 0..anneaux {
            for j in 0..secteurs {
                let a = i * (secteurs + 1) + j;
                let b = a + secteurs + 1;
                indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
            }
        }
        let uvs = (0..=anneaux)
            .flat_map(|i| {
                (0..=secteurs).map(move |j| [j as f32 / secteurs as f32, i as f32 / anneaux as f32])
            })
            .collect();
        Source {
            normales: Some(positions.clone()),
            uvs: Some(uvs),
            positions,
            indices,
        }
    }

    #[test]
    fn topologie_ouverte_et_fermee() {
        // Grille 4 × 4 : 16 arêtes de bord, 16 positions sur le bord, aucune couture.
        let g = grille(4);
        let t = topologie(&g.positions, &g.indices);
        assert_eq!((t.sommets_soudes, t.aretes_bord, t.sommets_bord), (25, 16, 16));
        assert_eq!((t.sommets_couture, t.aretes_non_manifold), (0, 0));
        // Tétraèdre à sommets dupliqués par face (normales plates) : fermé, 4 positions en couture.
        let coins = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let faces = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
        let positions: Vec<[f32; 3]> = faces.iter().flatten().map(|&k| coins[k]).collect();
        let indices: Vec<u32> = (0..12).collect();
        let t = topologie(&positions, &indices);
        assert_eq!((t.sommets_soudes, t.aretes_bord, t.sommets_bord), (4, 0, 0));
        assert_eq!(t.sommets_couture, 4);
    }

    #[test]
    fn diagnostic_d_une_grille() {
        // Grille plane de 512 triangles : éligible, ouverte ; le diagnostic donne une ligne complète.
        let g = grille(16);
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, g.positions.clone());
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, g.normales.clone().unwrap_or_default());
        m.insert_indices(Indices::U32(g.indices.clone()));
        let d = diagnostiquer(&m);
        assert_eq!((d.triangles, d.refus), (512, None));
        assert_eq!(d.topologie.as_ref().map(|t| t.aretes_bord), Some(64));
        assert_eq!(d.niveaux.len(), 2);
        assert_eq!(d.gardes, simplifier(&g).len());
        assert_eq!(d.ligne().split('\t').count(), ENTETE_DIAG.split('\t').count());
        // Petit maillage : refusé, sans niveau.
        let p = grille(4);
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p.positions);
        m.insert_indices(Indices::U32(p.indices));
        let d = diagnostiquer(&m);
        assert_eq!((d.refus, d.niveaux.len()), (Some(Refus::Petit), 0));
        assert_eq!(d.ligne().split('\t').count(), ENTETE_DIAG.split('\t').count());
    }

    #[test]
    fn simplification_d_une_sphere() {
        let s = sphere(32, 48);
        let n = simplifier(&s);
        let tri = s.indices.len() / 3;
        let parts: Vec<_> = n.iter().map(|k| (k.indices.len() / 3, k.erreur_m)).collect();
        println!("sphère de {tri} triangles : niveaux (triangles, erreur m) {parts:?}");
        assert_eq!(n.len(), 2, "LOD1 et LOD2 : {parts:?}");
        assert!(n[0].indices.len() / 3 <= tri * 6 / 10, "LOD1 ≈ 50 % : {parts:?}");
        assert!(n[1].indices.len() / 3 <= tri * 3 / 10, "LOD2 ≈ 20 % : {parts:?}");
        assert!(n[0].erreur_m > 0.0 && n[0].erreur_m <= n[1].erreur_m, "{parts:?}");
        // Erreur relative bornée par ERREUR_MAX, × la taille du maillage (2 m).
        assert!(n[1].erreur_m <= 2.0 * ERREUR_MAX + 1e-4, "{parts:?}");
        for k in &n {
            assert!(k.indices.iter().all(|&i| (i as usize) < s.positions.len()));
        }
    }

    #[test]
    fn grille_a_bords_verrouilles() {
        // Grille plane : l'intérieur se simplifie, le bord reste en place (aucun sommet de bord perdu).
        let s = grille(24);
        let n = simplifier(&s);
        assert!(!n.is_empty());
        let bord = |i: u32| {
            let p = s.positions[i as usize];
            p[0] == 0.0 || p[0] == 24.0 || p[2] == 0.0 || p[2] == 24.0
        };
        let bords_source: std::collections::HashSet<u32> =
            s.indices.iter().copied().filter(|&i| bord(i)).collect();
        for k in &n {
            let bords: std::collections::HashSet<u32> =
                k.indices.iter().copied().filter(|&i| bord(i)).collect();
            assert_eq!(bords, bords_source, "bords verrouillés");
        }
    }

    #[test]
    fn petit_maillage_sans_lod() {
        let s = grille(8); // 128 triangles < MIN_TRIANGLES
        let m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, s.positions.clone())
            .with_inserted_indices(Indices::U32(s.indices.clone()));
        assert!(Source::du_maillage(&m).is_none());
        let s = grille(16); // 512 triangles
        let m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, s.positions.clone())
            .with_inserted_indices(Indices::U16(s.indices.iter().map(|&i| i as u16).collect()));
        let lu = Source::du_maillage(&m).expect("éligible");
        assert_eq!(lu.indices, s.indices);
        assert!(lu.normales.is_none() && lu.uvs.is_none());
    }

    #[test]
    fn cle_stable_et_sensible() {
        let a = sphere(16, 24);
        assert_eq!(a.cle(), a.clone().cle());
        assert_eq!(a.cle().len(), 64);
        let mut b = a.clone();
        b.positions[5][1] += 1e-4;
        assert_ne!(a.cle(), b.cle(), "position");
        let mut c = a.clone();
        c.indices.swap(0, 1);
        assert_ne!(a.cle(), c.cle(), "indices");
        let mut d = a.clone();
        d.normales = None;
        assert_ne!(a.cle(), d.cle(), "normales");
        let mut e = a.clone();
        if let Some(u) = e.uvs.as_mut() {
            u[3][0] += 1e-4;
        }
        assert_ne!(a.cle(), e.cle(), "uv");
        let mut f = a.clone();
        f.uvs = None;
        assert_ne!(a.cle(), f.cle(), "sans uv");
    }

    #[test]
    fn cache_relu_a_l_identique() {
        let s = sphere(16, 24);
        let n = simplifier(&s);
        let o = ecrire_cache(s.positions.len(), s.indices.len(), &n);
        assert_eq!(
            lire_cache(&o, s.positions.len(), s.indices.len()),
            Some(n.clone())
        );
        // Sans niveau (aucun gain) : relu vide.
        let vide = ecrire_cache(10, 30, &[]);
        assert_eq!(lire_cache(&vide, 10, 30), Some(Vec::new()));
    }

    #[test]
    fn cache_non_fiable_refuse() {
        let s = sphere(16, 24);
        let (ns, ni) = (s.positions.len(), s.indices.len());
        let n = simplifier(&s);
        let bon = ecrire_cache(ns, ni, &n);
        let refuse = |o: &[u8]| lire_cache(o, ns, ni).is_none();
        assert!(refuse(&bon[..bon.len() - 1]), "coupé");
        let mut plus = bon.clone();
        plus.push(0);
        assert!(refuse(&plus), "octet en trop");
        let mut magie = bon.clone();
        magie[0] = b'X';
        assert!(refuse(&magie), "en-tête");
        let mut version = bon.clone();
        version[8] ^= 1;
        assert!(refuse(&version), "version");
        assert!(lire_cache(&bon, ns + 1, ni).is_none(), "autre source");
        assert!(lire_cache(&bon, ns, ni + 3).is_none(), "autre source");
        // Indice hors des sommets (premier indice du premier niveau, à l'octet 24 + 8).
        let mut hors = bon.clone();
        hors[32..36].copy_from_slice(&(ns as u32).to_le_bytes());
        assert!(refuse(&hors), "indice hors des sommets");
        // Erreur NaN.
        let mut nan = bon.clone();
        nan[24..28].copy_from_slice(&f32::NAN.to_bits().to_le_bytes());
        assert!(refuse(&nan), "erreur NaN");
        // Nombre de niveaux hors limite.
        let mut trop = bon.clone();
        trop[20..24].copy_from_slice(&9u32.to_le_bytes());
        assert!(refuse(&trop), "trop de niveaux");
        // Compte non multiple de 3.
        let mut compte = bon.clone();
        let c = u32::from_le_bytes([compte[28], compte[29], compte[30], compte[31]]);
        compte[28..32].copy_from_slice(&(c - 1).to_le_bytes());
        assert!(refuse(&compte), "compte");
        assert!(refuse(&[]), "vide");
    }

    #[test]
    fn cache_ecrit_puis_relu_sur_disque() {
        let dossier = std::env::temp_dir().join(format!("mcf-lod-essai-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dossier);
        let s = sphere(16, 24);
        let r1 = traiter(s.clone(), Some(dossier.clone()));
        assert!(!r1.depuis_cache);
        let r2 = traiter(s.clone(), Some(dossier.clone()));
        assert!(r2.depuis_cache, "2e passage : cache");
        assert_eq!(r1.niveaux, r2.niveaux);
        // Fichier abîmé : refusé, refait, réécrit.
        let f = fichier_cache(&dossier, &s.cle());
        std::fs::write(&f, b"MCFLOD\0\0abime").expect("fichier du cache abîmé écrit");
        let r3 = traiter(s.clone(), Some(dossier.clone()));
        assert!(!r3.depuis_cache);
        assert_eq!(r3.niveaux, r1.niveaux);
        assert!(traiter(s, Some(dossier.clone())).depuis_cache);
        let _ = std::fs::remove_dir_all(&dossier);
    }

    #[test]
    fn compactage_garde_les_attributs() {
        let s = grille(4);
        let uv: Vec<[f32; 2]> = s.positions.iter().map(|p| [p[0] / 4.0, p[2] / 4.0]).collect();
        let m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, s.positions.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv.clone())
            .with_inserted_indices(Indices::U32(s.indices.clone()));
        // Un seul triangle, sommets 6, 11, 7.
        let c = compacter(&m, &[6, 11, 7]).expect("compacté");
        assert_eq!(c.count_vertices(), 3);
        let Some(VertexAttributeValues::Float32x3(p)) = c.attribute(Mesh::ATTRIBUTE_POSITION) else {
            panic!("positions");
        };
        assert_eq!(p, &vec![s.positions[6], s.positions[11], s.positions[7]]);
        let Some(VertexAttributeValues::Float32x2(t)) = c.attribute(Mesh::ATTRIBUTE_UV_0) else {
            panic!("uv");
        };
        assert_eq!(t, &vec![uv[6], uv[11], uv[7]]);
        assert_eq!(
            c.indices().map(|i| i.iter().collect::<Vec<_>>()),
            Some(vec![0, 1, 2])
        );
        assert!(compacter(&m, &[0, 1, 999]).is_none(), "indice hors des sommets");
    }

    #[test]
    fn debuts_selon_categorie_et_ecran() {
        // Erreurs nulles : seuils de la catégorie.
        assert_eq!(
            debuts_niveaux([80.0, 200.0], &[0.0, 0.0], 1.0, 1400.0, 200.0),
            vec![80.0, 200.0]
        );
        // Erreur de 10 cm au LOD1 : 1 pixel à 0,1 / ANGLE_PIXEL_REF ≈ 130 m.
        let d = debuts_niveaux([80.0, 200.0], &[0.1, 0.1], 1.0, 1400.0, 200.0);
        assert!((d[0] - 0.1 / ANGLE_PIXEL_REF).abs() < 0.01, "{d:?}");
        assert_eq!(d[1], 200.0);
        // Échelle 3 : erreur triplée.
        let d = debuts_niveaux([80.0, 200.0], &[0.1, 0.1], 3.0, 1400.0, 200.0);
        assert!(
            (d[0] - 0.3 / ANGLE_PIXEL_REF).abs() < 0.01 && d[1] > d[0],
            "{d:?}"
        );
        // Niveau qui commencerait dans le fondu de sortie : abandonné (et les suivants).
        assert_eq!(
            debuts_niveaux([15.0, 35.0], &[0.0, 0.0], 1.0, 60.0, 30.0),
            vec![15.0]
        );
        assert_eq!(
            debuts_niveaux([15.0, 35.0], &[0.0, 0.0], 1.0, 60.0, 24.0),
            vec![15.0, 35.0]
        );
        assert!(debuts_niveaux([15.0, 35.0], &[1.0, 1.0], 1.0, 60.0, 24.0).is_empty());
        // Débuts strictement croissants même si les seuils ne le sont pas.
        let d = debuts_niveaux([50.0, 20.0], &[0.0, 0.0], 1.0, 600.0, 80.0);
        assert_eq!(d, vec![50.0, 51.0]);
    }

    #[test]
    fn bandes_auto_contigues() {
        assert_eq!(bandes_auto(&[], 600.0), vec![(0.0, 600.0)]);
        assert_eq!(
            bandes_auto(&[80.0, 200.0], 1400.0),
            vec![(0.0, 80.0), (80.0, 200.0), (200.0, 1400.0)]
        );
    }
}

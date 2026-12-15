//! Dossier de projet de carte : lecture validée et bornée, écriture atomique de ce qui a changé.
//!
//! ```text
//! <dossier>/carte.mcfcarte.json   manifeste
//!          /reseau.json            réseau routier
//!          /quartiers.json         quartiers
//!          /contours.json          contours nommés (entrées de souterrain…)
//!          /paysage.json           marqueurs, rivières, grottes (facultatif)
//!          /references.json        calques de référence (facultatif)
//!          /references/r_<id>.png  leurs images, réencodées à l'import
//!          /batiments/c_X_Z.json   bâti par cellule
//!          /decor/c_X_Z.json       décor posé depuis la bibliothèque, par cellule (facultatif)
//!          /relief/page_X_Z.png    heightmap source 16 bits par page de 8 × 8 tuiles (v2, bords partagés)
//!          /relief/t_X_Z.png       heightmap source 16 bits par tuile (v1 seulement, voir `relief_fichiers`)
//!          /peinture/p_X_Z.png     peinture du sol par bloc de 64 m (facultatif, voir `peinture`)
//!          /calques/<nom>.mcfmap   objets posés
//!          /exports/               rendus (dérivés, régénérables)
//! ```
//!
//! Menaces couvertes : fichiers piégés (taille plafonnée, champs inconnus refusés, validation complète avant
//! usage), bombes PNG (dimensions vérifiées dans l'en-tête avant décodage), sortie du dossier (noms construits
//! par le code, liens symboliques refusés), perte de données (écriture atomique, rien n'est écrit si la carte est
//! invalide, manifeste écrit en dernier).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::batiments::{self, FichierBatiments};
use crate::carte::{Carte, Sale};
use crate::contours::Contours;
use crate::decor::{self, FichierDecor};
use crate::ids::Id;
use crate::manifeste::{Manifeste, nom_sur};
use crate::peinture::{self, Peinture};
use crate::quartiers::Quartiers;
use crate::references::{self, ImageRgba, References};
use crate::relief_fichiers;
use crate::reseau::Reseau;

/// Nom du manifeste.
pub const FICHIER_MANIFESTE: &str = "carte.mcfcarte.json";
/// Tailles maximales des fichiers lus.
pub const MAX_MANIFESTE: u64 = 1024 * 1024;
/// Réseau.
pub const MAX_RESEAU: u64 = 64 * 1024 * 1024;
/// Quartiers.
pub const MAX_QUARTIERS: u64 = 16 * 1024 * 1024;
/// Contours.
pub const MAX_CONTOURS: u64 = 16 * 1024 * 1024;
/// Taille maximale de `paysage.json`.
pub const MAX_PAYSAGE: u64 = 16 * 1024 * 1024;
/// Fichier de la végétation (facultatif : absent = aucune végétation, cartes d'avant E-23 comprises).
pub const FICHIER_VEGETATION: &str = "vegetation.json";
/// Taille maximale de `vegetation.json`.
pub const MAX_VEGETATION: u64 = 16 * 1024 * 1024;
/// Dossier des images de densité des biomes peints (`nature/<biome>.densite`, une par biome, facultatif).
pub const DOSSIER_NATURE: &str = "nature";
/// Extension d'une image de densité.
const EXT_DENSITE: &str = "densite";
/// Taille maximale du fichier de palettes de biomes de l'éditeur (`assets/nature/biomes.json`).
pub const MAX_PALETTES: u64 = 4 * 1024 * 1024;
/// Poids maximal de `references.json` (octets).
pub const MAX_REFERENCES_JSON: u64 = 1024 * 1024;
/// Une cellule de bâti.
pub const MAX_CELLULE: u64 = 32 * 1024 * 1024;
/// Une tuile PNG (v1) et une page PNG (v2) : plafonds définis avec leur format.
pub use crate::relief_fichiers::{MAX_PAGE, MAX_TUILE};
/// Calques d'objets maximum.
pub const MAX_CALQUES: usize = 256;

pub(crate) fn erreur(chemin: &Path, e: impl std::fmt::Display) -> String {
    format!("{} : {e}", chemin.display())
}

pub(crate) fn verifier_pas_lien(chemin: &Path) -> Result<(), String> {
    match fs::symlink_metadata(chemin) {
        Ok(m) if m.file_type().is_symlink() => Err(erreur(chemin, "lien symbolique refusé")),
        Ok(_) => Ok(()),
        Err(e) => Err(erreur(chemin, e)),
    }
}

pub(crate) fn lire_borne(chemin: &Path, max: u64) -> Result<Vec<u8>, String> {
    verifier_pas_lien(chemin)?;
    let meta = fs::metadata(chemin).map_err(|e| erreur(chemin, e))?;
    if !meta.is_file() || meta.len() > max {
        return Err(erreur(
            chemin,
            format!("fichier absent ou trop gros (max {max} octets)"),
        ));
    }
    fs::read(chemin).map_err(|e| erreur(chemin, e))
}

pub(crate) fn lire_json<T: DeserializeOwned>(chemin: &Path, max: u64) -> Result<T, String> {
    let octets = lire_borne(chemin, max)?;
    // serde_json garde la dernière valeur d'une clé répétée : une fusion Git mal résolue (deux éléments de même
    // identifiant dans un objet) remplacerait un élément en silence. Refus explicite avant la lecture typée.
    serde_json::from_slice::<SansCleEnDouble>(&octets)
        .map_err(|e| erreur(chemin, format!("JSON refusé : {e}")))?;
    serde_json::from_slice(&octets).map_err(|e| erreur(chemin, format!("JSON refusé : {e}")))
}

/// Palettes de biomes de l'éditeur (onglet Nature) : taille bornée, clés en double refusées, champs connus seulement,
/// puis toutes les bornes de `mcf_vegetation` vérifiées.
pub fn lire_palettes(chemin: &Path) -> Result<mcf_vegetation::Palettes, String> {
    let p: mcf_vegetation::Palettes = lire_json(chemin, MAX_PALETTES)?;
    p.valider().map_err(|e| erreur(chemin, e))?;
    Ok(p)
}

/// Parcours d'un document JSON qui refuse un objet où une clé apparaît deux fois. La profondeur reste bornée par
/// la limite de récursion de serde_json (128).
struct SansCleEnDouble;

impl<'de> serde::Deserialize<'de> for SansCleEnDouble {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(VisiteurSansDouble)
    }
}

struct VisiteurSansDouble;

impl<'de> serde::de::Visitor<'de> for VisiteurSansDouble {
    type Value = SansCleEnDouble;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("une valeur JSON")
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(SansCleEnDouble)
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(SansCleEnDouble)
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(SansCleEnDouble)
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(SansCleEnDouble)
    }
    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(SansCleEnDouble)
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(SansCleEnDouble)
    }
    fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(SansCleEnDouble)
    }
    fn visit_some<D: serde::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        serde::Deserialize::deserialize(d)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut s: A) -> Result<Self::Value, A::Error> {
        while s.next_element::<SansCleEnDouble>()?.is_some() {}
        Ok(SansCleEnDouble)
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
        let mut vues = std::collections::HashSet::new();
        while let Some(cle) = m.next_key::<String>()? {
            m.next_value::<SansCleEnDouble>()?;
            if !vues.insert(cle) {
                return Err(serde::de::Error::custom("clé en double dans un objet"));
            }
        }
        Ok(SansCleEnDouble)
    }
}

/// Table des correspondances d'identifiants (`correspondances.json`, facultative : absente = vide). Voir
/// [`crate::correspondances`].
pub fn lire_correspondances(dossier: &Path) -> Result<crate::correspondances::Correspondances, String> {
    let chemin = dossier.join(crate::correspondances::FICHIER);
    match fs::symlink_metadata(&chemin) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(crate::correspondances::Correspondances::default());
        }
        Err(e) => return Err(erreur(&chemin, e)),
        Ok(_) => {}
    }
    let c: crate::correspondances::Correspondances = lire_json(&chemin, crate::correspondances::MAX_OCTETS)?;
    c.valider().map_err(|e| erreur(&chemin, e))?;
    Ok(c)
}

/// Images de densité des biomes de `vegetation.json` (`nature/<biome>.densite`). Une image absente = biome non
/// peint. Fichiers bornés, liens refusés ; un fichier sans biome connu n'est pas lu.
fn lire_densites(dossier: &Path, v: &mut mcf_vegetation::VegetationCarte) -> Result<(), String> {
    if v.biomes.is_empty() {
        return Ok(());
    }
    let d = dossier.join(DOSSIER_NATURE);
    match fs::symlink_metadata(&d) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(erreur(&d, e)),
        Ok(_) => verifier_pas_lien(&d)?,
    }
    for (id, b) in &mut v.biomes {
        if !mcf_vegetation::fichier::id_prereglage_valide(id) {
            return Err(erreur(&d, format!("identifiant de biome invalide : {id:?}")));
        }
        let chemin = d.join(format!("{id}.{EXT_DENSITE}"));
        match fs::symlink_metadata(&chemin) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(erreur(&chemin, e)),
            Ok(_) => verifier_pas_lien(&chemin)?,
        }
        let octets = lire_borne(&chemin, mcf_vegetation::densite::MAX_OCTETS as u64)?;
        b.densite = mcf_vegetation::CoucheDensite::decoder(&octets).map_err(|e| erreur(&chemin, e))?;
    }
    Ok(())
}

/// Écrit les images de densité des biomes peints et retire celles des biomes qui n'existent plus (ou plus peints).
fn ecrire_densites(cible: &Path, v: &mcf_vegetation::VegetationCarte) -> Result<(), String> {
    let d = cible.join(DOSSIER_NATURE);
    let mut gardes = std::collections::BTreeSet::new();
    for (id, b) in &v.biomes {
        if b.densite.is_empty() {
            continue;
        }
        if !mcf_vegetation::fichier::id_prereglage_valide(id) {
            return Err(erreur(&d, format!("identifiant de biome invalide : {id:?}")));
        }
        if gardes.is_empty() {
            fs::create_dir_all(&d).map_err(|e| erreur(&d, e))?;
            verifier_pas_lien(&d)?;
        }
        let nom = format!("{id}.{EXT_DENSITE}");
        let chemin = d.join(&nom);
        mcf_map::write_atomic(&chemin, &b.densite.encoder()).map_err(|e| erreur(&chemin, e))?;
        gardes.insert(nom);
    }
    if fs::symlink_metadata(&d).is_err() {
        return Ok(());
    }
    verifier_pas_lien(&d)?;
    for entree in fs::read_dir(&d).map_err(|e| erreur(&d, e))? {
        let chemin = entree.map_err(|e| erreur(&d, e))?.path();
        let nom = chemin
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_owned();
        let est_densite = chemin.extension().and_then(|e| e.to_str()) == Some(EXT_DENSITE);
        if est_densite && !gardes.contains(&nom) {
            verifier_pas_lien(&chemin)?;
            fs::remove_file(&chemin).map_err(|e| erreur(&chemin, e))?;
        }
    }
    if gardes.is_empty() && fs::read_dir(&d).map_err(|e| erreur(&d, e))?.next().is_none() {
        fs::remove_dir(&d).map_err(|e| erreur(&d, e))?;
    }
    Ok(())
}

pub(crate) fn ecrire_json<T: Serialize>(chemin: &Path, v: &T) -> Result<(), String> {
    let mut texte = serde_json::to_vec_pretty(v).map_err(|e| erreur(chemin, e))?;
    texte.push(b'\n');
    mcf_map::write_atomic(chemin, &texte).map_err(|e| erreur(chemin, e))
}

fn nom_cellule(x: usize, z: usize) -> String {
    format!("c_{x:03}_{z:03}.json")
}

/// Calques lus : placements des calques présents, leurs images, et calques dont l'image manque.
type CalquesLus = (
    References,
    BTreeMap<Id, ImageRgba>,
    BTreeMap<Id, references::Reference>,
);

/// `references.json` (facultatif : absent dans les projets antérieurs) et ses images, validés. Une image **absente**
/// (calque hors git, par exemple sur un serveur ou en CI) n'est pas une erreur : le calque est mis à part
/// (`Carte::references_absentes`, à signaler par l'appelant). Une image présente mais illisible, trop grosse ou de
/// mauvaise taille reste une erreur. Sans `images` (ouverture pour le jeu), le dossier `references/` n'est pas touché :
/// tous les calques sont mis à part comme absents.
fn lire_references(dossier: &Path, m: &Manifeste, images: bool) -> Result<CalquesLus, String> {
    let chemin = dossier.join("references.json");
    if !chemin.exists() {
        return Ok((References::default(), BTreeMap::new(), BTreeMap::new()));
    }
    let mut refs: References = lire_json(&chemin, MAX_REFERENCES_JSON)?;
    refs.valider(m).map_err(|e| erreur(&chemin, e))?;
    if !images {
        let absentes = std::mem::take(&mut refs.references);
        return Ok((refs, BTreeMap::new(), absentes));
    }
    let d = dossier.join("references");
    let manquantes: Vec<Id> = refs
        .references
        .keys()
        .copied()
        .filter(|id| {
            let f = d.join(references::nom_fichier(*id));
            matches!(fs::symlink_metadata(&f), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        })
        .collect();
    let absentes: BTreeMap<Id, references::Reference> = manquantes
        .into_iter()
        .filter_map(|id| refs.references.remove(&id).map(|r| (id, r)))
        .collect();
    if refs.references.is_empty() {
        return Ok((refs, BTreeMap::new(), absentes));
    }
    verifier_pas_lien(&d)?;
    let mut images = BTreeMap::new();
    for (id, r) in &refs.references {
        let f = d.join(references::nom_fichier(*id));
        let image =
            references::decoder_png(&lire_borne(&f, references::MAX_OCTETS)?).map_err(|e| erreur(&f, e))?;
        if image.largeur != r.largeur_px || image.hauteur != r.hauteur_px {
            return Err(erreur(&f, "dimensions différentes de references.json"));
        }
        images.insert(*id, image);
    }
    Ok((refs, images, absentes))
}

/// Dossier `peinture/` (facultatif) : noms `p_X_Z.png` stricts, liens refusés, blocs validés et dans la carte.
fn lire_peinture(dossier: &Path, m: &Manifeste) -> Result<Peinture, String> {
    let d = dossier.join("peinture");
    let mut p = Peinture::default();
    if !d.exists() {
        return Ok(p);
    }
    verifier_pas_lien(&d)?;
    for entree in fs::read_dir(&d).map_err(|e| erreur(&d, e))? {
        let chemin = entree.map_err(|e| erreur(&d, e))?.path();
        let nom = chemin.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !nom.starts_with("p_") {
            continue;
        }
        let k =
            peinture::bloc_du_nom(nom).ok_or_else(|| erreur(&chemin, "nom de bloc de peinture refusé"))?;
        if p.bloc(k).is_some() {
            return Err(erreur(&chemin, "bloc de peinture en double"));
        }
        if p.nb_blocs() >= peinture::MAX_BLOCS {
            return Err(erreur(&chemin, "trop de blocs de peinture"));
        }
        let b = peinture::decoder_bloc(&lire_borne(&chemin, peinture::MAX_OCTETS_BLOC)?)
            .map_err(|e| erreur(&chemin, e))?;
        p.poser(k, Some(b));
    }
    p.valider(m).map_err(|e| erreur(&d, e))?;
    Ok(p)
}

impl Carte {
    /// Écrit `references.json`, les images manquantes, et supprime nos images devenues orphelines.
    fn ecrire_references(&self, cible: &Path) -> Result<(), String> {
        let d = cible.join("references");
        fs::create_dir_all(&d).map_err(|e| erreur(&d, e))?;
        verifier_pas_lien(&d)?;
        let mut a_garder = std::collections::BTreeSet::new();
        for id in self.references.references.keys() {
            let nom = references::nom_fichier(*id);
            let f = d.join(&nom);
            // Absente, ou peinte depuis le dernier enregistrement : (ré)écrite.
            if !f.exists() || self.sale.images.contains(id) {
                let image = self
                    .images_references
                    .get(id)
                    .ok_or_else(|| format!("image du calque {id} absente"))?;
                let octets = references::encoder_png(image)?;
                mcf_map::write_atomic(&f, &octets).map_err(|e| erreur(&f, e))?;
            }
            a_garder.insert(nom);
        }
        // Les calques dont l'image manque restent dans le fichier (voir `Carte::references_absentes`).
        if self.references_absentes.is_empty() {
            ecrire_json(&cible.join("references.json"), &self.references)?;
        } else {
            let mut tout = self.references.clone();
            for (id, r) in &self.references_absentes {
                tout.references.entry(*id).or_insert_with(|| r.clone());
            }
            ecrire_json(&cible.join("references.json"), &tout)?;
        }
        // Seuls nos propres fichiers `r_<16 hex>.png` sont supprimés.
        for entree in fs::read_dir(&d).map_err(|e| erreur(&d, e))?.flatten() {
            let nom = entree.file_name().to_string_lossy().into_owned();
            let a_nous = nom.len() == 22
                && nom.starts_with("r_")
                && nom.ends_with(".png")
                && nom[2..18].bytes().all(|b| b.is_ascii_hexdigit());
            if a_nous && !a_garder.contains(&nom) {
                fs::remove_file(entree.path()).map_err(|e| erreur(&entree.path(), e))?;
            }
        }
        Ok(())
    }

    /// Convertit une image quelconque (vue satellite, plan) vers la convention des cartes sources et importe les deux
    /// résultats comme calques : la carte couleurs (visible) et la carte de relief **proposée** (masquée, même calage
    /// puisque même cadrage). Rien n'est appliqué au relief : l'auteur cale, vérifie, puis « Appliquer comme relief ».
    /// Renvoie les identifiants (couleurs, relief) et la conversion (altitudes du noir et du blanc, parts).
    pub fn convertir_et_importer_fichier(
        &mut self,
        chemin: &Path,
    ) -> Result<(Id, Id, crate::conversion::Conversion), String> {
        let octets = lire_borne(chemin, references::MAX_OCTETS)?;
        let image = references::decoder_png(&octets).map_err(|e| erreur(chemin, e))?;
        let c = crate::conversion::convertir(&image, &crate::conversion::Reglages::default())
            .map_err(|e| erreur(chemin, e))?;
        let base: String = chemin
            .file_stem()
            .map(|n| {
                n.to_string_lossy()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(40)
                    .collect()
            })
            .filter(|n: &String| !n.trim().is_empty())
            .unwrap_or_else(|| "carte".into());
        let couleurs = self.importer_reference(
            &format!("{base} (couleurs)"),
            &references::encoder_png(&c.couleurs)?,
        )?;
        let relief = self.importer_reference(
            &format!("{base} (relief proposé)"),
            &references::encoder_png(&c.relief)?,
        )?;
        self.modifier_reference(relief, "Masquer le relief proposé", |r| {
            r.visible = false;
            Ok(())
        })?;
        Ok((couleurs, relief, c))
    }

    /// Importe une image PNG choisie par l'utilisateur comme calque de référence (lecture bornée, liens refusés). Le
    /// nom affiché est celui du fichier.
    pub fn importer_reference_fichier(&mut self, chemin: &Path) -> Result<Id, String> {
        let octets = lire_borne(chemin, references::MAX_OCTETS)?;
        let nom: String = chemin
            .file_stem()
            .map(|n| {
                n.to_string_lossy()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(references::MAX_NOM)
                    .collect()
            })
            .filter(|n: &String| !n.trim().is_empty())
            .unwrap_or_else(|| "calque".into());
        self.importer_reference(&nom, &octets)
            .map_err(|e| erreur(chemin, e))
    }

    /// Ouvre un projet de carte. Tout est validé avant d'être rendu ; un fichier refusé fait échouer l'ouverture.
    pub fn ouvrir(dossier: &Path) -> Result<Carte, String> {
        Self::ouvrir_avec(dossier, true)
    }

    /// Ouvre un projet de carte pour le jeu (client, serveur) : comme [`Carte::ouvrir`], mais rien n'est lu dans les
    /// dossiers exclus de l'empreinte ([`crate::empreinte::DOSSIERS_EXCLUS`]) : les images des calques de
    /// référence (`references/`, outil de calage de l'éditeur, hors git) ne sont ni lues ni décodées, et leurs
    /// calques sont mis à part dans [`Carte::references_absentes`] (un enregistrement les garde). `exports/` n'est
    /// lu par aucune ouverture.
    pub fn ouvrir_pour_jeu(dossier: &Path) -> Result<Carte, String> {
        Self::ouvrir_avec(dossier, false)
    }

    fn ouvrir_avec(dossier: &Path, images_references: bool) -> Result<Carte, String> {
        verifier_pas_lien(dossier)?;
        let manifeste: Manifeste = lire_json(&dossier.join(FICHIER_MANIFESTE), MAX_MANIFESTE)?;
        manifeste.valider().map_err(|e| format!("manifeste : {e}"))?;
        let reseau: Reseau = lire_json(&dossier.join("reseau.json"), MAX_RESEAU)?;
        let quartiers: Quartiers = lire_json(&dossier.join("quartiers.json"), MAX_QUARTIERS)?;
        let contours: Contours = lire_json(&dossier.join("contours.json"), MAX_CONTOURS)?;
        let chemin_paysage = dossier.join("paysage.json");
        let paysage: crate::paysage::Paysage = if chemin_paysage.exists() {
            lire_json(&chemin_paysage, MAX_PAYSAGE)?
        } else {
            crate::paysage::Paysage::default()
        };
        let chemin_vegetation = dossier.join(FICHIER_VEGETATION);
        let vegetation: mcf_vegetation::VegetationCarte = match fs::symlink_metadata(&chemin_vegetation) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => mcf_vegetation::VegetationCarte::default(),
            Err(e) => return Err(erreur(&chemin_vegetation, e)),
            Ok(_) => lire_json(&chemin_vegetation, MAX_VEGETATION)?,
        };
        let mut vegetation = vegetation;
        lire_densites(dossier, &mut vegetation)?;
        let (refs, images_refs, references_absentes) =
            lire_references(dossier, &manifeste, images_references)?;
        let references = (refs, images_refs);
        let mut tous = BTreeMap::new();
        let dossier_bat = dossier.join("batiments");
        if dossier_bat.exists() {
            verifier_pas_lien(&dossier_bat)?;
            for entree in fs::read_dir(&dossier_bat).map_err(|e| erreur(&dossier_bat, e))? {
                let chemin = entree.map_err(|e| erreur(&dossier_bat, e))?.path();
                let nom = chemin.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !(nom.starts_with("c_") && nom.ends_with(".json")) {
                    continue;
                }
                let f: FichierBatiments = lire_json(&chemin, MAX_CELLULE)?;
                if f.format != batiments::FORMAT || !batiments::VERSIONS_LUES.contains(&f.version) {
                    return Err(erreur(&chemin, "format de bâti non géré"));
                }
                // Migration 1 → 2 : rien à convertir, mais un fichier v1 ne peut pas contenir de modèle.
                if f.version == 1 && f.batiments.values().any(|b| b.modele.is_some()) {
                    return Err(erreur(&chemin, "bâti v1 avec un modèle (réservé à la v2)"));
                }
                for (id, b) in f.batiments {
                    if tous.insert(id, b).is_some() {
                        return Err(erreur(&chemin, format!("bâtiment {id} en double")));
                    }
                }
            }
        }
        let mut tout_decor = BTreeMap::new();
        let dossier_decor = dossier.join("decor");
        if dossier_decor.exists() {
            verifier_pas_lien(&dossier_decor)?;
            for entree in fs::read_dir(&dossier_decor).map_err(|e| erreur(&dossier_decor, e))? {
                let chemin = entree.map_err(|e| erreur(&dossier_decor, e))?.path();
                let nom = chemin.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !(nom.starts_with("c_") && nom.ends_with(".json")) {
                    continue;
                }
                verifier_pas_lien(&chemin)?;
                let f: FichierDecor = lire_json(&chemin, MAX_CELLULE)?;
                if f.format != decor::FORMAT || f.version != decor::VERSION {
                    return Err(erreur(&chemin, "format de décor non géré"));
                }
                for (id, o) in f.objets {
                    if tout_decor.insert(id, o).is_some() {
                        return Err(erreur(&chemin, format!("objet de décor {id} en double")));
                    }
                    if tout_decor.len() > decor::MAX_OBJETS {
                        return Err(erreur(&chemin, "trop d'objets de décor"));
                    }
                }
            }
        }
        let relief = relief_fichiers::lire_relief(dossier, &manifeste)?;
        let peinture = lire_peinture(dossier, &manifeste)?;
        let mut calques = BTreeMap::new();
        let dossier_calques = dossier.join("calques");
        if dossier_calques.exists() {
            verifier_pas_lien(&dossier_calques)?;
            for entree in fs::read_dir(&dossier_calques).map_err(|e| erreur(&dossier_calques, e))? {
                let chemin = entree.map_err(|e| erreur(&dossier_calques, e))?.path();
                let Some(nom) = chemin
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| n.strip_suffix(".mcfmap"))
                else {
                    continue;
                };
                if !nom_sur(nom) {
                    return Err(erreur(&chemin, "nom de calque non sûr"));
                }
                verifier_pas_lien(&chemin)?;
                let charge = mcf_map::load_file(&chemin, None).map_err(|e| erreur(&chemin, e))?;
                calques.insert(nom.to_owned(), charge.map);
                if calques.len() > MAX_CALQUES {
                    return Err("trop de calques".into());
                }
            }
        }
        let mut carte = Carte::assembler(
            dossier.to_path_buf(),
            manifeste,
            reseau,
            quartiers,
            contours,
            references,
            tous,
            relief,
            calques,
        );
        carte.decor = tout_decor;
        carte.references_absentes = references_absentes;
        carte.paysage = paysage;
        carte.vegetation = vegetation;
        carte.peinture = peinture;
        carte.valider()?;
        // Le relief est quantifié sur 16 bits, les sols JSON ne le sont pas. Reconnaître
        // l'ancien profil automatique à un demi-pas près, après validation du tracé.
        let tolerance =
            (carte.manifeste.altitude_max_m - carte.manifeste.altitude_min_m) / (2. * 65535.) + 1e-5;
        for g in carte.paysage.grottes.values_mut() {
            if g.genre == crate::paysage::GenreSouterrain::Tunnel
                && (g.sols[0] - carte.relief.hauteur(g.points[0])).abs() <= tolerance
                && crate::paysage::proposer_sols(&g.points, &carte.relief, g.hauteur_m, &carte.manifeste)
                    .iter()
                    .zip(&g.sols)
                    .all(|(a, b)| (a - b).abs() <= tolerance)
            {
                g.sols = crate::paysage::sols_tunnel(&g.points, &carte.relief);
            }
        }
        Ok(carte)
    }

    /// Enregistre dans `dossier` (ou le dossier courant). Un nouveau dossier doit être vide ou inexistant.
    /// N'écrit que ce qui a changé ; n'écrit rien si la carte est invalide.
    pub fn enregistrer(&mut self, dossier: Option<&Path>) -> Result<(), String> {
        self.fin_trait();
        self.valider()?;
        let cible: PathBuf = match (dossier, &self.dossier) {
            (Some(d), Some(actuel)) if d == actuel.as_path() => actuel.clone(),
            (Some(d), _) => {
                if d.exists() {
                    verifier_pas_lien(d)?;
                    if fs::read_dir(d).map_err(|e| erreur(d, e))?.next().is_some() {
                        return Err(erreur(d, "dossier non vide : choisissez un dossier neuf"));
                    }
                }
                // Nouveau dossier : tout est à écrire.
                let (tx, tz) = self.manifeste.tuiles();
                self.sale = Sale {
                    manifeste: true,
                    reseau: true,
                    quartiers: true,
                    contours: true,
                    references: true,
                    paysage: true,
                    vegetation: true,
                    batiments: true,
                    decor: true,
                    relief: (0..tz).flat_map(|z| (0..tx).map(move |x| (x, z))).collect(),
                    calques: self.calques.keys().cloned().collect(),
                    images: std::collections::BTreeSet::new(),
                    peinture: self.peinture.blocs().map(|(k, _)| *k).collect(),
                };
                d.to_path_buf()
            }
            (None, Some(actuel)) => actuel.clone(),
            (None, None) => return Err("aucun dossier choisi".into()),
        };
        fs::create_dir_all(&cible).map_err(|e| erreur(&cible, e))?;
        verifier_pas_lien(&cible)?;
        // Ordre d'écriture (E-24, spec § 4 et § 5) : relief d'abord, puis le reste, puis le manifeste en dernier.
        // Une coupure avant la fin laisse l'ancien manifeste, qui décrit toujours le format des fichiers.
        relief_fichiers::ecrire_relief(&cible, &self.manifeste, &self.relief, &self.sale.relief)?;
        if self.sale.reseau {
            ecrire_json(&cible.join("reseau.json"), &self.reseau)?;
        }
        if self.sale.quartiers {
            // Un fichier lu en v1 s'écrit en version courante (lecture v1 : sous-ensemble de la v2).
            self.quartiers.version = crate::quartiers::VERSION;
            ecrire_json(&cible.join("quartiers.json"), &self.quartiers)?;
        }
        if self.sale.contours {
            ecrire_json(&cible.join("contours.json"), &self.contours)?;
        }
        if self.sale.references {
            self.ecrire_references(&cible)?;
        }
        if self.sale.paysage {
            // Un paysage lu en v1 s'écrit en version courante (lecture v1 : sous-ensemble de la v2).
            self.paysage.version = crate::paysage::VERSION;
            ecrire_json(&cible.join("paysage.json"), &self.paysage)?;
        }
        if self.sale.vegetation {
            // Végétation vide : pas de fichier (une carte sans végétation reste identique sur le disque).
            let chemin = cible.join(FICHIER_VEGETATION);
            if !self.vegetation.est_vide() {
                ecrire_json(&chemin, &self.vegetation)?;
            } else if fs::symlink_metadata(&chemin).is_ok() {
                verifier_pas_lien(&chemin)?;
                fs::remove_file(&chemin).map_err(|e| erreur(&chemin, e))?;
            }
            ecrire_densites(&cible, &self.vegetation)?;
        }
        if self.sale.batiments {
            let d = cible.join("batiments");
            fs::create_dir_all(&d).map_err(|e| erreur(&d, e))?;
            let cellules = batiments::par_cellule(&self.manifeste, &self.batiments);
            let mut a_garder = std::collections::BTreeSet::new();
            for ((x, z), contenu) in cellules {
                let nom = nom_cellule(x, z);
                ecrire_json(
                    &d.join(&nom),
                    &FichierBatiments {
                        format: batiments::FORMAT.into(),
                        version: batiments::version_requise(contenu.values()),
                        batiments: contenu,
                    },
                )?;
                a_garder.insert(nom);
            }
            // Cellules devenues vides : seuls nos propres fichiers `c_*.json` sont supprimés.
            for entree in fs::read_dir(&d).map_err(|e| erreur(&d, e))?.flatten() {
                let nom = entree.file_name().to_string_lossy().into_owned();
                if nom.starts_with("c_") && nom.ends_with(".json") && !a_garder.contains(&nom) {
                    fs::remove_file(entree.path()).map_err(|e| erreur(&entree.path(), e))?;
                }
            }
        }
        if self.sale.decor {
            let d = cible.join("decor");
            fs::create_dir_all(&d).map_err(|e| erreur(&d, e))?;
            let mut a_garder = std::collections::BTreeSet::new();
            for ((x, z), contenu) in decor::par_cellule(&self.manifeste, &self.decor) {
                let nom = nom_cellule(x, z);
                ecrire_json(
                    &d.join(&nom),
                    &FichierDecor {
                        format: decor::FORMAT.into(),
                        version: decor::VERSION,
                        objets: contenu,
                    },
                )?;
                a_garder.insert(nom);
            }
            // Cellules devenues vides : seuls nos propres fichiers `c_*.json` sont supprimés.
            for entree in fs::read_dir(&d).map_err(|e| erreur(&d, e))?.flatten() {
                let nom = entree.file_name().to_string_lossy().into_owned();
                if nom.starts_with("c_") && nom.ends_with(".json") && !a_garder.contains(&nom) {
                    fs::remove_file(entree.path()).map_err(|e| erreur(&entree.path(), e))?;
                }
            }
        }
        if !self.sale.peinture.is_empty() {
            let d = cible.join("peinture");
            fs::create_dir_all(&d).map_err(|e| erreur(&d, e))?;
            verifier_pas_lien(&d)?;
            for k in self.sale.peinture.clone() {
                let f = d.join(peinture::nom_fichier(k));
                match self.peinture.bloc(k) {
                    Some(b) => {
                        let octets = peinture::encoder_bloc(b)?;
                        mcf_map::write_atomic(&f, &octets).map_err(|e| erreur(&f, e))?;
                    }
                    None => {
                        if f.exists() {
                            fs::remove_file(&f).map_err(|e| erreur(&f, e))?;
                        }
                    }
                }
            }
        }
        for nom in self.sale.calques.clone() {
            if !nom_sur(&nom) {
                return Err(format!("nom de calque non sûr : {nom}"));
            }
            let chemin = cible.join("calques").join(format!("{nom}.mcfmap"));
            match self.calques.get(&nom) {
                Some(c) => mcf_map::save_file(&chemin, c).map_err(|e| erreur(&chemin, e))?,
                None => {
                    if chemin.exists() {
                        fs::remove_file(&chemin).map_err(|e| erreur(&chemin, e))?;
                    }
                }
            }
        }
        if self.sale.manifeste {
            ecrire_json(&cible.join(FICHIER_MANIFESTE), &self.manifeste)?;
        }
        self.dossier = Some(cible);
        self.sale = Sale::default();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gabarits::{Densite, Famille};
    use crate::ids::Id;
    use crate::relief::Pinceau;
    use mcf_geo::ClasseRoute;

    #[test]
    fn ancien_tunnel_ouvert_sans_modifier_les_sols_regles_ou_enterres() {
        use crate::paysage::{GenreSouterrain::Tunnel, proposer_sols};
        let d = dossier_test("tunnels");
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 256.)).expect("carte");
        let axe = [[-40., 0.], [40., 0.]];
        let ancien = c.creuser_grotte(&axe, Tunnel, (10., 6.), None).expect("ancien");
        let regle = c.creuser_grotte(&axe, Tunnel, (10., 6.), None).expect("manuel");
        let enterre = c
            .creuser_grotte(&axe, Tunnel, (10., 6.), Some(4.))
            .expect("enterré");
        let profil = proposer_sols(&axe, &c.relief, 6., &c.manifeste);
        assert!(profil[1] < profil[0]);
        c.paysage.grottes.get_mut(&ancien).expect("ancien").sols = profil;
        c.paysage.grottes.get_mut(&regle).expect("manuel").sols[1] = -2.;
        c.enregistrer(Some(&d)).expect("enregistrer");
        let r = Carte::ouvrir(&d).expect("ouvrir");
        assert_eq!(
            r.paysage.grottes[&ancien].sols,
            crate::paysage::sols_tunnel(&axe, &r.relief)
        );
        for id in [regle, enterre] {
            assert_eq!(r.paysage.grottes[&id], c.paysage.grottes[&id]);
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn paysage_aller_retour_et_piege() {
        let d = dossier_test("paysage");
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        c.poser_marqueur("Départ", ("carte_spawn", [60, 200, 90]), [10.0, -20.0])
            .expect("marqueur");
        c.tracer_riviere(&[[-200.0, 0.0], [200.0, 10.0]], 6.0, 1.0)
            .expect("rivière");
        c.creuser_grotte(
            &[[0.0, 100.0], [40.0, 120.0]],
            crate::paysage::GenreSouterrain::Egout,
            (3.0, 2.5),
            Some(4.0),
        )
        .expect("grotte");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let r = Carte::ouvrir(&d).expect("ouvrir");
        assert_eq!(r.paysage, c.paysage);
        // Carte d'avant le paysage : pas de fichier, paysage vide.
        fs::remove_file(d.join("paysage.json")).expect("retirer");
        assert!(Carte::ouvrir(&d).expect("ouvrir").paysage.marqueurs.is_empty());
        // Fichier piégé : refusé.
        fs::write(
            d.join("paysage.json"),
            r#"{"format":"mcfpaysage","version":1,"marqueurs":{"00000000000000000000000000000001":{"nom":"x","icone":"carte_repere","couleur":[1,2,3],"position":[1e12,0]}}}"#,
        )
        .expect("écrire");
        assert!(Carte::ouvrir(&d).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    /// Palettes livrées avec l'éditeur : lues et valides ; un fichier piégé (clé en double) est refusé.
    #[test]
    fn palettes_de_l_editeur_lues() {
        let livrees = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mcf_editor/assets/nature/biomes.json");
        let p = lire_palettes(&livrees).expect("palettes");
        assert!(p.biomes.len() >= 5);
        let d = dossier_test("palettes");
        fs::create_dir_all(&d).expect("dossier");
        let texte = fs::read_to_string(&livrees).expect("lire");
        let piege = texte.replacen("\"version\"", "\"version\": 1, \"version\"", 1);
        fs::write(d.join("biomes.json"), piege).expect("écrire");
        assert!(lire_palettes(&d.join("biomes.json")).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    fn vegetation_essai() -> mcf_vegetation::VegetationCarte {
        use mcf_vegetation::*;
        let mut v = VegetationCarte::default();
        v.prereglages.insert(
            "pinede".into(),
            Prereglage {
                nom: "Pinède".into(),
                couche: Couche::Foret,
                densite_ha: 200.0,
                especes: vec![Espece {
                    catalogue: 1,
                    sorte: Sorte::Arbre,
                    espacement_m: 7.0,
                    poids_coeur: 1.0,
                    poids_lisiere: 0.2,
                    pente_max: 0.8,
                    altitude_min_m: -5.0,
                    altitude_max_m: 500.0,
                    variation_echelle: 0.2,
                    inclinaison_max_mrad: 120,
                }],
                bosquets: Bosquets {
                    echelle_m: 45.0,
                    clairieres: 0.3,
                    densite_clairiere: 0.1,
                },
            },
        );
        v.zones.push(ZoneCarte {
            id: 1,
            prereglage: "pinede".into(),
            polygone: Polygone::nouveau(vec![[-100.0, -100.0], [100.0, -100.0], [0.5, 100.25]])
                .expect("polygone"),
            graine: 42,
            lisiere_m: 15.0,
            densite: 1.0,
        });
        v.pinceaux = Pinceaux::nouveaux(vec![
            PinceauDensite::nouveau(Couche::Foret, [0.0, 0.0], 20.0, 0.0).expect("pinceau"),
        ])
        .expect("pinceaux");
        v
    }

    /// Végétation (E-23 V2) : carte sans végétation inchangée sur le disque, aller-retour sans perte, annulation,
    /// fichiers piégés refusés à l'ouverture.
    #[test]
    fn biomes_peints_aller_retour_et_fichiers_retires() {
        use mcf_vegetation::*;
        let d = dossier_test("biomes");
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let plante = Plante {
            modele: "rtl_chene".into(),
            sorte: Sorte::Arbre,
            poids: 1.0,
            echelle: [0.9, 1.1],
            pente_max: 0.9,
            altitude_m: [-10.0, 900.0],
            espacement_m: 6.0,
            collision: Collision::Tronc { rayon_m: 0.4 },
            distance_m: 1_500.0,
        };
        let biome = Biome {
            nom: "Forêt".into(),
            vignette: "rtl_chene".into(),
            arret_neige: true,
            strates: vec![Strate {
                couche: Couche::Foret,
                densite_ha: 150.0,
                bosquets: Bosquets {
                    echelle_m: 80.0,
                    clairieres: 0.2,
                    densite_clairiere: 0.2,
                },
                plantes: vec![plante],
            }],
        };
        let mut densite = CoucheDensite::default();
        densite.peindre([10.0, -20.0], 40.0, 1.0, false).expect("peindre");
        let mut v = VegetationCarte::default();
        v.biomes.insert(
            "foret".into(),
            BiomeCarte {
                biome,
                graine: 3,
                densite,
            },
        );
        v.neige = Some(NeigeAltitude::default());
        c.remplacer_vegetation(v.clone()).expect("végétation");
        c.enregistrer(None).expect("enregistrer");
        let fichier = d.join(DOSSIER_NATURE).join("foret.densite");
        assert!(fichier.exists());
        assert_eq!(Carte::ouvrir(&d).expect("ouvrir").vegetation, v);

        // Fichier piégé : refusé à l'ouverture.
        let bon = fs::read(&fichier).expect("lire");
        fs::write(&fichier, &bon[..bon.len() - 3]).expect("tronquer");
        assert!(Carte::ouvrir(&d).is_err());
        fs::write(&fichier, &bon).expect("remettre");

        // Peint hors de la carte (512 m) : refusé.
        let mut hors = v.clone();
        let b = hors.biomes.get_mut("foret").expect("biome");
        b.densite
            .peindre([2_000.0, 0.0], 30.0, 1.0, false)
            .expect("peindre");
        assert!(c.remplacer_vegetation(hors).is_err());

        // Biome retiré : son image disparaît, puis le dossier vide.
        c.remplacer_vegetation(VegetationCarte::default()).expect("vider");
        c.enregistrer(None).expect("enregistrer");
        assert!(!fichier.exists());
        assert!(!d.join(DOSSIER_NATURE).exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn vegetation_aller_retour_absente_et_pieges() {
        let d = dossier_test("vegetation");
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let chemin = d.join(FICHIER_VEGETATION);
        assert!(!chemin.exists(), "carte sans végétation : aucun fichier");
        assert!(Carte::ouvrir(&d).expect("ouvrir").vegetation.est_vide());

        let v = vegetation_essai();
        c.remplacer_vegetation(v.clone()).expect("végétation");
        assert!(c.sale.vegetation);
        c.enregistrer(None).expect("enregistrer");
        let texte = fs::read_to_string(&chemin).expect("fichier écrit");
        let r = Carte::ouvrir(&d).expect("ouvrir");
        assert_eq!(r.vegetation, v);

        // Annuler : végétation vide ; enregistrer retire le fichier.
        assert!(c.annuler().is_some());
        assert!(c.vegetation.est_vide());
        c.enregistrer(None).expect("enregistrer");
        assert!(!chemin.exists());
        assert!(c.refaire().is_some());
        assert_eq!(c.vegetation, v);

        // Zone hors de la carte (512 m de côté) : refusée à la pose.
        let mut hors = v.clone();
        hors.zones[0].polygone =
            mcf_vegetation::Polygone::nouveau(vec![[0.0, 0.0], [900.0, 0.0], [0.0, 900.0]])
                .expect("polygone");
        assert!(c.remplacer_vegetation(hors).is_err());
        assert_eq!(c.vegetation, v, "refus : rien ne change");

        // Fichiers piégés : chacun fait échouer l'ouverture.
        let pieges = [
            texte.replacen(
                "\"zones\"",
                "\"script\": 1,
  \"zones\"",
                1,
            ),
            texte.replacen(
                "-100.0,
",
                "-9000.0,
",
                1,
            ),
            texte.replacen("\"version_algorithme\": 1", "\"version_algorithme\": 99", 1),
            texte.replacen(
                "\"prereglages\": {",
                "\"prereglages\": {
    \"pinede\": 1,",
                1,
            ),
            texte.replacen("\"rayon_m\": 20.0", "\"rayon_m\": 0.1", 1),
        ];
        for (k, p) in pieges.iter().enumerate() {
            assert_ne!(p, &texte, "piège {k} : motif absent");
            fs::write(&chemin, p).expect("écrire");
            assert!(Carte::ouvrir(&d).is_err(), "piège {k} accepté");
        }
        // Clé en double (fusion Git mal résolue) : refus explicite.
        let e = {
            fs::write(&chemin, &pieges[3]).expect("écrire");
            Carte::ouvrir(&d).expect_err("doublon")
        };
        assert!(e.contains("clé en double"), "{e}");
        // Fichier trop gros : refusé avant toute lecture JSON.
        fs::write(&chemin, vec![b' '; MAX_VEGETATION as usize + 1]).expect("écrire");
        assert!(Carte::ouvrir(&d).expect_err("trop gros").contains("trop gros"));
        fs::write(&chemin, &texte).expect("écrire");
        assert_eq!(Carte::ouvrir(&d).expect("ouvrir").vegetation, v);
        let _ = fs::remove_dir_all(&d);
    }

    /// Deux éléments de même identifiant dans un objet JSON (fusion Git mal résolue) : refus, jamais un
    /// remplacement silencieux. Les correspondances absentes donnent une table vide ; présentes, elles sont validées.
    #[test]
    fn cle_en_double_refusee_et_correspondances() {
        let d = dossier_test("doublon");
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        let m = c
            .poser_marqueur("Départ", ("carte_spawn", [60, 200, 90]), [10.0, -20.0])
            .expect("marqueur");
        c.enregistrer(Some(&d)).expect("enregistrer");
        assert!(Carte::ouvrir(&d).is_ok());
        let chemin = d.join("paysage.json");
        let texte = fs::read_to_string(&chemin).expect("lire");
        let debut = texte.find(&format!("\"{m}\"")).expect("clé du marqueur");
        let fin = debut + texte[debut..].find('}').expect("fin du marqueur") + 1;
        let double = format!("{},{}{}", &texte[..fin], &texte[debut..fin], &texte[fin..]);
        fs::write(&chemin, double).expect("écrire");
        let e = Carte::ouvrir(&d).expect_err("doublon refusé");
        assert!(e.contains("clé en double"), "{e}");
        fs::write(&chemin, texte).expect("écrire");

        assert!(lire_correspondances(&d).expect("absent").entrees.is_empty());
        let fichier = d.join(crate::correspondances::FICHIER);
        fs::write(
            &fichier,
            r#"{"format":"mcfcorrespondances","version":1,"entrees":[{"ancien":"0000000000000001","nouveau":"0000000000000002","date":"2026-12-05T10:00:00Z"}]}"#,
        )
        .expect("écrire");
        assert_eq!(lire_correspondances(&d).expect("lu").entrees.len(), 1);
        fs::write(
            &fichier,
            r#"{"format":"mcfcorrespondances","version":1,"entrees":[{"ancien":"0000000000000001","nouveau":"0000000000000001","date":"2026-12-05T10:00:00Z"}]}"#,
        )
        .expect("écrire");
        assert!(lire_correspondances(&d).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    fn dossier_test(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcf_carte_test_{nom}_{}", Id::nouveau()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn aller_retour_complet() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("essai", 512.0)).expect("carte");
        for k in [-100.0, 0.0, 100.0] {
            c.tracer_route(ClasseRoute::Rue, &[[-100.0, k], [100.0, k]], 2.0)
                .expect("h");
            c.tracer_route(ClasseRoute::Rue, &[[k, -100.0], [k, 100.0]], 2.0)
                .expect("v");
        }
        c.pinceau(Pinceau::Lever, [150.0, 150.0], 40.0, 12.0, 0.0);
        let a = c
            .affecter([50.0, 50.0], Famille::Commerce, Densite::Moyenne)
            .expect("affecter");
        c.lotir(a).expect("lotir");
        let d = dossier_test("aller_retour");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let relue = Carte::ouvrir(&d).expect("ouvrir");
        assert_eq!(relue.reseau, c.reseau);
        assert_eq!(relue.quartiers, c.quartiers);
        assert_eq!(relue.batiments, c.batiments);
        // Précision 16 bits sur 512 m de plage : < 8 mm.
        let ecart = relue
            .relief
            .h
            .iter()
            .zip(&c.relief.h)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(ecart < 0.008, "écart de relief {ecart}");
        // Dossier non vide refusé.
        let mut autre = Carte::nouvelle(Manifeste::nouveau("autre", 256.0)).expect("carte");
        assert!(autre.enregistrer(Some(&d)).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn decor_aller_retour_annulation_et_pieges() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("decor", 512.0)).expect("carte");
        let a = c.poser_objet("bench_wood", [10.0, 20.0], 45.0).expect("poser");
        let b = c.poser_objet("tree_oak", [-200.0, 150.0], 0.0).expect("poser");
        c.mettre_a_l_echelle(&[b], 1.5).expect("échelle");
        c.transformer_objets(&[a], &crate::Transformation::deplacement([2.0, 0.0]))
            .expect("déplacer");
        assert_eq!(c.decor[&a].position, [12.0, 20.0]);
        c.annuler();
        assert_eq!(c.decor[&a].position, [10.0, 20.0]);
        c.refaire();
        assert!(
            c.poser_objet("../piege", [0.0, 0.0], 0.0).is_err(),
            "identifiant non sûr refusé"
        );
        assert!(
            c.poser_objet("banc", [9_000.0, 0.0], 0.0).is_err(),
            "hors de la carte refusé"
        );
        let d = dossier_test("decor");
        c.enregistrer(Some(&d)).expect("enregistrer");
        assert_eq!(Carte::ouvrir(&d).expect("ouvrir").decor, c.decor);
        // Supprimer tout : les cellules vides disparaissent.
        c.supprimer_objets(&[a, b]).expect("supprimer");
        c.enregistrer(None).expect("enregistrer");
        assert!(fs::read_dir(d.join("decor")).expect("dossier").next().is_none());
        // Fichier piégé (champ inconnu) : la carte est refusée.
        fs::write(
            d.join("decor").join("c_000_000.json"),
            r#"{"format":"mcfdecor","version":1,"objets":{},"code":"x"}"#,
        )
        .expect("écrire");
        assert!(Carte::ouvrir(&d).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn peinture_aller_retour_annulation_et_pieges() {
        use crate::peinture::Surface;
        let mut c = Carte::nouvelle(Manifeste::nouveau("peinture", 512.0)).expect("carte");
        // Un geste de trois coups = une seule étape d'historique.
        for x in [0.0, 2.0, 4.0] {
            assert!(c.peindre_sol(Some(Surface::Dalles), [x, 0.0], 3.0, 0.5, 1.0));
        }
        c.fin_trait();
        assert_eq!(c.historique().0.last(), Some(&"Sol : Dalles"));
        assert_eq!(
            c.peinture.surface(&c.manifeste, [2.0, 0.0]).map(|s| s.0),
            Some(Surface::Dalles)
        );
        // Le trait passe sur le centre de la carte, coin commun de quatre blocs.
        assert_eq!(c.peinture.nb_blocs(), 4);
        c.annuler();
        assert_eq!(c.peinture.nb_blocs(), 0);
        c.refaire();
        assert_eq!(c.peinture.nb_blocs(), 4);
        let d = dossier_test("peinture");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let relue = Carte::ouvrir(&d).expect("ouvrir");
        let blocs = |c: &Carte| {
            c.peinture
                .blocs()
                .map(|(k, b)| (*k, b.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(blocs(&relue), blocs(&c));
        // Tout gommer : le fichier du bloc disparaît.
        c.peindre_sol(None, [2.0, 0.0], 10.0, 1.0, 1.0);
        c.fin_trait();
        c.enregistrer(None).expect("enregistrer");
        assert!(
            fs::read_dir(d.join("peinture"))
                .expect("dossier")
                .next()
                .is_none()
        );
        // Fichiers piégés : nom non conforme, bloc hors de la carte, contenu qui n'est pas un PNG.
        let png = crate::peinture::encoder_bloc(relue.peinture.blocs().next().expect("bloc").1).expect("png");
        for (nom, octets) in [
            ("p_1_x.png", png.clone()),
            ("p_050_000.png", png.clone()),
            ("p_000_000.png", b"pas un png".to_vec()),
        ] {
            fs::write(d.join("peinture").join(nom), octets).expect("écrire");
            assert!(Carte::ouvrir(&d).is_err(), "{nom} accepté");
            fs::remove_file(d.join("peinture").join(nom)).expect("retirer");
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn batiments_modelises_aller_retour_et_migration_v1() {
        let fiche = crate::catalogue::Fiche {
            materiaux_enseigne: Vec::new(),
            id: "superette".into(),
            nom: "Supérette".into(),
            famille: Famille::Commerce,
            fichier: "superette/Superette.glb".into(),
            largeur_m: 17.0,
            profondeur_m: 12.7,
            hauteur_m: 5.22,
            centre_m: [0.0, 0.35],
            portes_exterieures: Vec::new(),
        };
        let mut c = Carte::nouvelle(Manifeste::nouveau("modeles", 512.0)).expect("carte");
        let id = c.poser_modele(&fiche, [40.0, -30.0], 30.0, None).expect("poser");
        c.transformer_batiments(
            &[id],
            &batiments::Transformation {
                delta: [2.0, 1.0],
                dy_m: -1.5,
                cap_deg: 45.0,
                pivot: [40.0, -30.0],
                tangage_deg: 4.0,
                roulis_deg: 0.0,
            },
        )
        .expect("tourner");
        let b = &c.batiments[&id];
        assert_eq!(b.decalage_y_m, -1.5);
        assert_eq!(b.modele.as_ref().map(|m| m.tangage_deg), Some(4.0));
        assert_eq!(c.batiments[&id].modele.as_ref().map(|m| m.cap_deg), Some(75.0));
        c.modifier("Choisir l'enseigne", |tx| {
            tx.batiment(id)
                .and_then(|b| b.modele.as_mut())
                .expect("modèle")
                .enseigne = Some(batiments::Enseigne {
                texte: "MCF MARCHÉ".into(),
                ..Default::default()
            });
            Ok(())
        })
        .expect("enseigne");
        let avec_enseigne = c.batiments[&id].clone();
        c.annuler();
        assert!(
            c.batiments[&id]
                .modele
                .as_ref()
                .expect("modèle")
                .enseigne
                .is_none()
        );
        c.refaire();
        assert_eq!(c.batiments[&id], avec_enseigne);
        assert!(
            c.modifier("Enseigne invalide", |tx| {
                tx.batiment(id)
                    .and_then(|b| b.modele.as_mut())
                    .expect("modèle")
                    .enseigne
                    .as_mut()
                    .expect("enseigne")
                    .texte = "nom\ninvalide".into();
                Ok(())
            })
            .is_err()
        );
        assert_eq!(c.batiments[&id], avec_enseigne);
        let d = dossier_test("modeles");
        c.enregistrer(Some(&d)).expect("enregistrer");
        assert_eq!(Carte::ouvrir(&d).expect("ouvrir").batiments, c.batiments);
        // Un fichier v1 (sans modèle) se lit toujours ; un v1 qui contient un modèle est refusé.
        let cellule = fs::read_dir(d.join("batiments"))
            .expect("dossier")
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "json"))
            .expect("cellule");
        let v2 = fs::read_to_string(&cellule).expect("lire");
        assert!(v2.contains("\"version\": 2"), "{v2}");
        fs::write(&cellule, v2.replace("\"version\": 2", "\"version\": 1")).expect("écrire");
        assert!(Carte::ouvrir(&d).is_err());
        c.modifier("Retirer le modèle", |tx| {
            if let Some(b) = tx.batiment(id) {
                b.modele = None;
            }
            Ok(())
        })
        .expect("retirer");
        let sans = serde_json::to_string_pretty(&batiments::FichierBatiments {
            format: batiments::FORMAT.into(),
            version: 1,
            batiments: c.batiments.clone(),
        })
        .expect("json");
        fs::write(&cellule, sans).expect("écrire");
        assert_eq!(Carte::ouvrir(&d).expect("v1 lue").batiments, c.batiments);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn fichiers_pieges_refuses() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("piege", 256.0)).expect("carte");
        let d = dossier_test("piege");
        c.enregistrer(Some(&d)).expect("enregistrer");
        // Champ inconnu.
        let m = fs::read_to_string(d.join(FICHIER_MANIFESTE)).expect("lire");
        fs::write(d.join(FICHIER_MANIFESTE), m.replacen("{", "{\"pirate\": 1,", 1)).expect("écrire");
        assert!(Carte::ouvrir(&d).is_err());
        fs::write(d.join(FICHIER_MANIFESTE), m).expect("écrire");
        assert!(Carte::ouvrir(&d).is_ok());
        // Tuile aux mauvaises dimensions.
        let mut petit = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut petit, 4, 4);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Sixteen);
            let mut w = enc.write_header().expect("en-tête");
            w.write_image_data(&[0u8; 32]).expect("données");
        }
        fs::write(d.join("relief").join(relief_fichiers::nom_page(0, 0)), petit).expect("écrire");
        assert!(Carte::ouvrir(&d).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    fn png_rgba(l: u32, h: u32) -> Vec<u8> {
        let image = ImageRgba {
            largeur: l,
            hauteur: h,
            rgba: std::sync::Arc::new((0..l * h * 4).map(|i| (i % 251) as u8).collect()),
        };
        references::encoder_png(&image).expect("png")
    }

    #[test]
    fn calque_a_image_absente_ignore_mais_garde() {
        // Les images de calques restent hors git : une carte clonée (serveur, CI) a references.json sans les PNG.
        let mut c = Carte::nouvelle(Manifeste::nouveau("absent", 512.0)).expect("carte");
        let garde = c.importer_reference("Garde", &png_rgba(8, 8)).expect("import");
        let perdu = c.importer_reference("Perdu", &png_rgba(10, 6)).expect("import");
        let d = dossier_test("calque_absent");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let png = d.join("references").join(references::nom_fichier(perdu));
        let octets = fs::read(&png).expect("lire");
        fs::remove_file(&png).expect("retirer");
        let mut lue = Carte::ouvrir(&d).expect("une image absente n'empêche pas d'ouvrir");
        assert_eq!(
            lue.references.references.keys().copied().collect::<Vec<_>>(),
            vec![garde]
        );
        assert_eq!(
            lue.references_absentes.keys().copied().collect::<Vec<_>>(),
            vec![perdu]
        );
        // Enregistrer ne perd pas le calage du calque absent.
        lue.modifier_reference(garde, "Opacité", |r| {
            r.opacite = 0.3;
            Ok(())
        })
        .expect("modifier");
        lue.enregistrer(None).expect("enregistrer");
        fs::write(&png, octets).expect("remettre");
        let revenue = Carte::ouvrir(&d).expect("ouvrir");
        assert_eq!(revenue.references.references.len(), 2);
        assert!(revenue.references_absentes.is_empty());
        assert_eq!(
            revenue.references.references[&perdu],
            c.references.references[&perdu]
        );
        assert_eq!(revenue.references.references[&garde].opacite, 0.3);
        // Une image présente mais abîmée reste refusée.
        fs::write(&png, b"pas un png").expect("abimer");
        assert!(Carte::ouvrir(&d).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn calques_de_reference_aller_retour_annulation_et_pieges() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("refs", 512.0)).expect("carte");
        let id = c
            .importer_reference("Plan directeur", &png_rgba(40, 20))
            .expect("import");
        assert!((c.references.references[&id].m_par_px - 512.0 / 40.0).abs() < 1e-9);
        c.modifier_reference(id, "Opacité", |r| {
            r.opacite = 0.8;
            Ok(())
        })
        .expect("modifier");
        assert!(
            c.modifier_reference(id, "Opacité", |r| {
                r.opacite = 2.0;
                Ok(())
            })
            .is_err(),
            "une valeur invalide est refusée et rien n'est changé"
        );
        assert_eq!(c.references.references[&id].opacite, 0.8);
        let d = dossier_test("refs");
        c.enregistrer(Some(&d)).expect("enregistrer");
        let relue = Carte::ouvrir(&d).expect("ouvrir");
        assert_eq!(relue.references, c.references);
        assert_eq!(relue.images_references, c.images_references);

        // Calque gris peint après un premier enregistrement : l'image (déjà sur le disque) est réécrite.
        let gris = ImageRgba {
            largeur: 16,
            hauteur: 16,
            rgba: std::sync::Arc::new(vec![90; 16 * 16 * 4]),
        };
        let relief = c
            .importer_reference("relief", &references::encoder_png(&gris).expect("png"))
            .expect("import");
        c.enregistrer(None).expect("enregistrer");
        c.peindre_reference(
            relief,
            crate::relief_image::PinceauCalque::Assombrir,
            [0.0, 0.0],
            80.0,
            1.0,
            0.0,
        )
        .expect("peindre");
        c.fin_trait();
        c.enregistrer(None).expect("enregistrer");
        assert!(c.sale.propre());
        let relue = Carte::ouvrir(&d).expect("ouvrir");
        assert_eq!(relue.images_references[&relief], c.images_references[&relief]);
        c.retirer_reference(relief).expect("retirer");
        c.enregistrer(None).expect("enregistrer");

        // Retrait puis annulation : l'image revient sans être réimportée ; enregistrée, l'orpheline disparaît.
        c.retirer_reference(id).expect("retirer");
        c.enregistrer(None).expect("enregistrer");
        assert!(!d.join("references").join(references::nom_fichier(id)).exists());
        c.annuler();
        c.enregistrer(None).expect("enregistrer");
        assert!(
            Carte::ouvrir(&d)
                .expect("ouvrir")
                .references
                .references
                .contains_key(&id)
        );

        // Image remplacée par une autre taille : refusée à l'ouverture.
        let f = d.join("references").join(references::nom_fichier(id));
        let bonne = fs::read(&f).expect("lire");
        fs::write(&f, png_rgba(41, 20)).expect("écrire");
        assert!(Carte::ouvrir(&d).is_err());
        fs::write(&f, bonne).expect("écrire");
        // Chemin glissé dans le JSON : champ inconnu, refusé.
        let j = d.join("references.json");
        let texte = fs::read_to_string(&j).expect("lire");
        fs::write(
            &j,
            texte.replacen("\"nom\"", "\"fichier\": \"../../x.png\", \"nom\"", 1),
        )
        .expect("écrire");
        assert!(Carte::ouvrir(&d).is_err());
        fs::write(&j, texte).expect("écrire");
        assert!(Carte::ouvrir(&d).is_ok());
        // Image illisible à l'import : rien n'est ajouté.
        let avant = c.references.clone();
        assert!(c.importer_reference("x", b"pas une image").is_err());
        assert_eq!(c.references, avant);
        let _ = fs::remove_dir_all(&d);
    }
}

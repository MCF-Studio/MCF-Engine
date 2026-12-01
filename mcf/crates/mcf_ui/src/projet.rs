//! Projet d'interfaces : un dossier dont `interfaces/` contient les `*.mcfui.json` et `interfaces/images/` les PNG.
//!
//! Toute lecture et écriture passe par un **identifiant** validé ([`id_interface_sur`], [`nom_image_sur`]) résolu
//! sous `<projet>/interfaces/` : aucun chemin ne vient d'un fichier. Liens symboliques et jonctions refusés sur tout
//! le trajet, lectures bornées, écritures validées puis atomiques. Supprimer déplace dans `<projet>/.corbeille/`.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use mcf_scene::projet::ecrire_atomique;

use crate::format::{EXTENSION, Interface, MAX_OCTETS, MAX_SEGMENTS, id_interface_sur, nom_image_sur};

/// Dossier des interfaces dans un projet.
pub const DOSSIER_INTERFACES: &str = "interfaces";
/// Sous-dossier des images (dans `interfaces/`) : jamais un identifiant d'interface.
pub const DOSSIER_IMAGES: &str = "images";
/// Dossier de la corbeille dans un projet.
pub const DOSSIER_CORBEILLE: &str = ".corbeille";
/// Fichiers listés au plus (interfaces, images).
pub const MAX_FICHIERS: usize = 10_000;
/// Taille maximale d'une image (octets).
pub const MAX_OCTETS_IMAGE: u64 = 8 * 1024 * 1024;
/// Côté maximal d'une image (px).
pub const MAX_COTE_IMAGE: u32 = 4096;

/// Un projet ouvert.
#[derive(Debug, Clone)]
pub struct Projet {
    racine: PathBuf,
}

fn est_lien(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        // Jonctions et autres points d'analyse : traités comme des liens.
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Crée le dossier s'il manque ; refuse un lien ou un fichier à sa place.
fn dossier_ordinaire(p: &Path) -> Result<(), String> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() && !est_lien(&m) => Ok(()),
        Ok(_) => Err(format!("{} : dossier ordinaire attendu", p.display())),
        Err(_) => fs::create_dir(p).map_err(|e| format!("{} : {e}", p.display())),
    }
}

/// Lit un fichier ordinaire (pas un lien), d'au plus `max` octets, sans jamais lire plus.
fn lire_borne(chemin: &Path, max: u64) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(chemin).map_err(|e| format!("{} : {e}", chemin.display()))?;
    if !meta.is_file() || est_lien(&meta) {
        return Err(format!("{} : fichier ordinaire attendu", chemin.display()));
    }
    if meta.len() > max {
        return Err(format!(
            "{} : fichier trop gros (max {max} octets)",
            chemin.display()
        ));
    }
    let mut octets = Vec::with_capacity(meta.len() as usize);
    fs::File::open(chemin)
        .and_then(|f| f.take(max + 1).read_to_end(&mut octets))
        .map_err(|e| format!("{} : {e}", chemin.display()))?;
    if octets.len() as u64 > max {
        return Err(format!(
            "{} : fichier trop gros (max {max} octets)",
            chemin.display()
        ));
    }
    Ok(octets)
}

/// Dimensions d'un PNG lues dans l'en-tête (signature + bloc IHDR), **avant** tout décodage. Refuse un faux PNG ou
/// une image de plus de [`MAX_COTE_IMAGE`] px de côté (bombe de décompression).
pub fn verifier_png(octets: &[u8]) -> Result<(u32, u32), String> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if octets.len() < 33 || octets[..8] != SIGNATURE || &octets[12..16] != b"IHDR" {
        return Err("ce n'est pas un fichier PNG".into());
    }
    let lire = |i: usize| u32::from_be_bytes([octets[i], octets[i + 1], octets[i + 2], octets[i + 3]]);
    let (l, h) = (lire(16), lire(20));
    if l == 0 || h == 0 || l > MAX_COTE_IMAGE || h > MAX_COTE_IMAGE {
        return Err(format!(
            "image de {l} × {h} px refusée (1 à {MAX_COTE_IMAGE} px de côté)"
        ));
    }
    Ok((l, h))
}

impl Projet {
    /// Ouvre un dossier projet existant (crée `interfaces/` et `interfaces/images/` s'ils manquent).
    pub fn ouvrir(racine: impl Into<PathBuf>) -> Result<Self, String> {
        let racine = racine.into();
        let meta = fs::symlink_metadata(&racine).map_err(|e| format!("{} : {e}", racine.display()))?;
        if !meta.is_dir() || est_lien(&meta) {
            return Err(format!("{} : dossier ordinaire attendu", racine.display()));
        }
        let p = Self { racine };
        dossier_ordinaire(&p.dossier_interfaces())?;
        dossier_ordinaire(&p.dossier_images())?;
        Ok(p)
    }

    /// Dossier racine du projet.
    pub fn racine(&self) -> &Path {
        &self.racine
    }

    /// `<projet>/interfaces`.
    pub fn dossier_interfaces(&self) -> PathBuf {
        self.racine.join(DOSSIER_INTERFACES)
    }

    /// `<projet>/interfaces/images`.
    pub fn dossier_images(&self) -> PathBuf {
        self.dossier_interfaces().join(DOSSIER_IMAGES)
    }

    /// Chemin du fichier d'une interface (identifiant validé, jamais sous `images/`). Aucun lien symbolique accepté
    /// entre `interfaces/` et le fichier.
    pub fn chemin(&self, id: &str) -> Result<PathBuf, String> {
        if !id_interface_sur(id) || id.split('/').next() == Some(DOSSIER_IMAGES) {
            return Err(format!(
                "identifiant d'interface invalide : « {id} » (a-z, 0-9, _, - et / ; pas sous « images/ »)"
            ));
        }
        let mut p = self.dossier_interfaces();
        let segments: Vec<&str> = id.split('/').collect();
        for (i, s) in segments.iter().enumerate() {
            if i + 1 == segments.len() {
                p.push(format!("{s}{EXTENSION}"));
            } else {
                p.push(s);
            }
            if let Ok(m) = fs::symlink_metadata(&p)
                && est_lien(&m)
            {
                return Err(format!("{} : lien symbolique refusé", p.display()));
            }
        }
        Ok(p)
    }

    /// L'interface existe.
    pub fn existe(&self, id: &str) -> bool {
        self.chemin(id).is_ok_and(|p| p.is_file())
    }

    /// Identifiants de toutes les interfaces, triés. Ignore `images/`, les autres fichiers, les noms invalides, les
    /// liens et les dossiers cachés.
    pub fn lister(&self) -> Result<Vec<String>, String> {
        let mut ids = Vec::new();
        let mut pile = vec![(self.dossier_interfaces(), String::new(), 0usize)];
        while let Some((dossier, prefixe, profondeur)) = pile.pop() {
            let lecture = fs::read_dir(&dossier).map_err(|e| format!("{} : {e}", dossier.display()))?;
            for entree in lecture.flatten() {
                let Ok(meta) = fs::symlink_metadata(entree.path()) else {
                    continue;
                };
                if est_lien(&meta) {
                    continue;
                }
                let nom = entree.file_name().to_string_lossy().into_owned();
                if meta.is_dir() {
                    let images = profondeur == 0 && nom == DOSSIER_IMAGES;
                    if !images && profondeur + 1 < MAX_SEGMENTS && !nom.starts_with('.') {
                        pile.push((entree.path(), format!("{prefixe}{nom}/"), profondeur + 1));
                    }
                } else if let Some(base) = nom.strip_suffix(EXTENSION) {
                    let id = format!("{prefixe}{base}");
                    if id_interface_sur(&id) {
                        ids.push(id);
                        if ids.len() > MAX_FICHIERS {
                            return Err(format!("trop d'interfaces dans le projet (max {MAX_FICHIERS})"));
                        }
                    }
                }
            }
        }
        ids.sort();
        Ok(ids)
    }

    /// Lit et valide une interface (fichier ordinaire, lecture bornée).
    pub fn lire(&self, id: &str) -> Result<Interface, String> {
        let chemin = self.chemin(id)?;
        let octets = lire_borne(&chemin, MAX_OCTETS).map_err(|e| format!("interface « {id} » : {e}"))?;
        let texte = String::from_utf8(octets).map_err(|_| format!("interface « {id} » : UTF-8 invalide"))?;
        Interface::depuis_json(&texte).map_err(|e| format!("interface « {id} » : {e}"))
    }

    /// Valide puis écrit atomiquement une interface (dossiers intermédiaires créés).
    pub fn ecrire(&self, id: &str, interface: &Interface) -> Result<(), String> {
        let texte = interface.vers_json()?;
        let chemin = self.chemin(id)?;
        if let Some(parent) = chemin.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{} : {e}", parent.display()))?;
            // Recontrôle après création : aucun segment ne doit être un lien.
            self.chemin(id)?;
        }
        ecrire_atomique(&chemin, texte.as_bytes())
    }

    /// Crée une interface vide (refuse d'écraser).
    pub fn creer(&self, id: &str, nom: &str) -> Result<Interface, String> {
        if self.existe(id) {
            return Err(format!("l'interface « {id} » existe déjà"));
        }
        let i = Interface::nouvelle(nom);
        self.ecrire(id, &i)?;
        Ok(i)
    }

    /// Copie une interface sous un autre identifiant (refuse d'écraser).
    pub fn dupliquer(&self, source: &str, cible: &str) -> Result<(), String> {
        if self.existe(cible) {
            return Err(format!("l'interface « {cible} » existe déjà"));
        }
        let i = self.lire(source)?;
        self.ecrire(cible, &i)
    }

    /// Renomme une interface (refuse d'écraser). Aucune autre interface ne la référence.
    pub fn renommer(&self, ancien: &str, nouveau: &str) -> Result<(), String> {
        if self.existe(nouveau) {
            return Err(format!("l'interface « {nouveau} » existe déjà"));
        }
        let i = self.lire(ancien)?;
        self.ecrire(nouveau, &i)?;
        let source = self.chemin(ancien)?;
        fs::remove_file(&source).map_err(|e| format!("{} : {e}", source.display()))
    }

    /// Déplace une interface dans `<projet>/.corbeille/`. Rend le chemin dans la corbeille.
    pub fn supprimer(&self, id: &str) -> Result<PathBuf, String> {
        let chemin = self.chemin(id)?;
        if !chemin.is_file() {
            return Err(format!("interface « {id} » introuvable"));
        }
        let corbeille = self.racine.join(DOSSIER_CORBEILLE);
        dossier_ordinaire(&corbeille)?;
        let horodatage = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let cible = corbeille.join(format!("ui-{}-{horodatage}{EXTENSION}", id.replace('/', "__")));
        fs::rename(&chemin, &cible).map_err(|e| format!("interface « {id} » : {e}"))?;
        Ok(cible)
    }

    /// Noms des images PNG du projet, triés (fichiers ordinaires au nom valide seulement).
    pub fn lister_images(&self) -> Result<Vec<String>, String> {
        let dossier = self.dossier_images();
        let mut noms = Vec::new();
        for entree in fs::read_dir(&dossier)
            .map_err(|e| format!("{} : {e}", dossier.display()))?
            .flatten()
        {
            let Ok(meta) = fs::symlink_metadata(entree.path()) else {
                continue;
            };
            let nom = entree.file_name().to_string_lossy().into_owned();
            if meta.is_file() && !est_lien(&meta) && nom_image_sur(&nom) {
                noms.push(nom);
                if noms.len() > MAX_FICHIERS {
                    return Err(format!("trop d'images dans le projet (max {MAX_FICHIERS})"));
                }
            }
        }
        noms.sort();
        Ok(noms)
    }

    /// Octets d'une image du projet, vérifiés : nom valide, fichier ordinaire borné, en-tête PNG et dimensions
    /// admises. Le décodage reste à faire par l'appelant.
    pub fn lire_image(&self, nom: &str) -> Result<Vec<u8>, String> {
        if !nom_image_sur(nom) {
            return Err(format!("nom d'image invalide : « {nom} »"));
        }
        let octets = lire_borne(&self.dossier_images().join(nom), MAX_OCTETS_IMAGE)?;
        verifier_png(&octets).map_err(|e| format!("image « {nom} » : {e}"))?;
        Ok(octets)
    }

    /// Copie un PNG choisi par l'utilisateur dans `interfaces/images/` sous un nom valide (refuse d'écraser). Les
    /// mêmes contrôles qu'à la lecture s'appliquent avant toute écriture.
    pub fn importer_image(&self, source: &Path, nom: &str) -> Result<(), String> {
        if !nom_image_sur(nom) {
            return Err(format!(
                "nom d'image invalide : « {nom} » (a-z, 0-9, _, - puis .png)"
            ));
        }
        let cible = self.dossier_images().join(nom);
        if fs::symlink_metadata(&cible).is_ok() {
            return Err(format!("l'image « {nom} » existe déjà"));
        }
        let octets = lire_borne(source, MAX_OCTETS_IMAGE)?;
        verifier_png(&octets)?;
        ecrire_atomique(&cible, &octets)
    }
}

/// Nom d'image valide proposé à partir d'un nom de fichier quelconque (`Logo MCF.PNG` → `logo_mcf.png`).
pub fn nom_image_propose(fichier: &str) -> String {
    let base = fichier.rsplit_once('.').map_or(fichier, |(b, _)| b);
    let mut s: String = base
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' | '-' | '_' => c,
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            _ => '_',
        })
        .collect();
    s.truncate(56);
    if s.is_empty() {
        s.push_str("image");
    }
    format!("{s}.png")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{Contenu, Element, Texte};

    fn dossier_test(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcf_ui_{nom}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).expect("dossier de test");
        d
    }

    /// PNG minimal valide (1 × 1, blanc).
    fn png_1x1() -> Vec<u8> {
        vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
            0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xFF, 0xFF, 0xFF,
            0x7F, 0x00, 0x09, 0xFB, 0x03, 0xFD, 0x05, 0x43, 0x45, 0xCA, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
            0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ]
    }

    #[test]
    fn creer_lire_renommer_supprimer() {
        let d = dossier_test("cycle");
        let p = Projet::ouvrir(&d).expect("projet");
        let mut i = p.creer("menus/principal", "Menu principal").expect("création");
        assert!(p.creer("menus/principal", "x").is_err(), "pas d'écrasement");
        i.elements
            .push(Element::nouveau("Titre", Contenu::Texte(Texte::default())));
        p.ecrire("menus/principal", &i).expect("écriture");
        assert_eq!(p.lire("menus/principal").expect("lecture"), i);
        p.dupliquer("menus/principal", "menus/copie")
            .expect("duplication");
        assert_eq!(p.lister().expect("liste"), vec!["menus/copie", "menus/principal"]);
        p.renommer("menus/copie", "hud").expect("renommage");
        assert_eq!(p.lister().expect("liste"), vec!["hud", "menus/principal"]);
        let corb = p.supprimer("hud").expect("corbeille");
        assert!(corb.starts_with(d.join(DOSSIER_CORBEILLE)));
        assert_eq!(p.lister().expect("liste"), vec!["menus/principal"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn exemples_du_jeu_valides() {
        let jeu = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../jeu");
        let p = Projet::ouvrir(&jeu).expect("projet du jeu");
        let ids = p.lister().expect("liste");
        assert!(ids.contains(&"hud".to_string()) && ids.contains(&"menus/principal".to_string()));
        for id in ids {
            let i = p.lire(&id).unwrap_or_else(|e| panic!("{e}"));
            assert!(i.ordre_parents_dabord().is_some());
        }
    }

    #[test]
    fn identifiants_pieges_refuses() {
        let d = dossier_test("pieges");
        let p = Projet::ouvrir(&d).expect("projet");
        for id in [
            "../x",
            "a/../../b",
            "C:/x",
            "a\\b",
            "",
            "A",
            "images/x",
            "a//b",
            "/a",
        ] {
            assert!(p.chemin(id).is_err(), "{id}");
        }
        assert!(p.lire_image("../x.png").is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn images_controlees() {
        let d = dossier_test("images");
        let p = Projet::ouvrir(&d).expect("projet");
        let source = d.join("Logo MCF.PNG");
        fs::write(&source, png_1x1()).expect("png");
        let nom = nom_image_propose("Logo MCF.PNG");
        assert_eq!(nom, "logo_mcf.png");
        p.importer_image(&source, &nom).expect("import");
        assert!(p.importer_image(&source, &nom).is_err(), "pas d'écrasement");
        assert_eq!(p.lister_images().expect("liste"), vec!["logo_mcf.png"]);
        assert_eq!(
            p.lire_image("logo_mcf.png").expect("lecture").len(),
            png_1x1().len()
        );

        // Faux PNG.
        let faux = d.join("faux.png");
        fs::write(&faux, b"MZ\x90\x00 pas une image").expect("faux");
        assert!(p.importer_image(&faux, "faux.png").is_err());
        // Bombe : en-tête annonçant 100 000 × 100 000.
        let mut bombe = png_1x1();
        bombe[16..20].copy_from_slice(&100_000u32.to_be_bytes());
        assert!(matches!(verifier_png(&bombe), Err(e) if e.contains("refusée")));
        let _ = fs::remove_dir_all(&d);
    }
}

//! Empreinte du contenu d'un projet de carte (SHA-256, besoin B-01 du jeu) : le serveur et le client comparent leur
//! carte à la connexion. **Cohérence, pas sécurité** : un client modifié peut mentir ; la sécurité vient de
//! l'autorité du serveur.
//!
//! Format v1 (fixe, le même sur Windows et Linux) :
//! - fichiers retenus : tous les fichiers du dossier, sous-dossiers compris, **sauf** les dossiers de premier niveau
//!   [`DOSSIERS_EXCLUS`] (`exports/` : rendus régénérables ; `references/` : images des calques, hors git) et les
//!   fichiers que le système d'exploitation crée seul ([`NOMS_IGNORES`]). Les dossiers vides ne comptent pas (git ne
//!   les garde pas). Aucun de ces chemins n'est lu par `Carte::ouvrir_pour_jeu` ;
//! - chemin relatif en UTF-8, séparateur `/`, ordre croissant des octets du chemin ;
//! - octets hachés : `b"mcfempreinte\0v1\0"`, puis pour chaque fichier : longueur du chemin (u64 petit-boutiste),
//!   chemin, longueur du contenu (u64 petit-boutiste), contenu. Aucune ambiguïté entre fichiers voisins.
//!
//! Menaces couvertes : lien symbolique (refusé : il ferait lire hors du dossier), nom non portable (non UTF-8,
//! barre oblique inverse, caractère de contrôle : refusé), deux chemins qui ne diffèrent que par la casse (refusé :
//! Windows n'en garde qu'un, les empreintes divergeraient), arborescence démesurée (plafonds [`MAX_FICHIERS`],
//! [`MAX_PROFONDEUR`], [`MAX_OCTETS`]), fichier modifié pendant la lecture (taille relue, refus). La lecture est
//! en flux : un gros fichier ne charge pas la mémoire.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// Dossiers de premier niveau exclus de l'empreinte (comparaison sans casse ASCII, comme Windows).
pub const DOSSIERS_EXCLUS: [&str; 2] = ["exports", "references"];
/// Fichiers créés par le système (explorateur, Finder), ignorés partout (comparaison sans casse ASCII).
pub const NOMS_IGNORES: [&str; 3] = ["thumbs.db", "desktop.ini", ".ds_store"];
/// Nombre maximal de fichiers retenus.
pub const MAX_FICHIERS: usize = 200_000;
/// Profondeur maximale des sous-dossiers (la carte en a 1 aujourd'hui).
pub const MAX_PROFONDEUR: usize = 8;
/// Taille totale maximale des fichiers retenus (octets).
pub const MAX_OCTETS: u64 = 64 << 30;

/// En-tête des octets hachés (change si le format change).
const ENTETE: &[u8] = b"mcfempreinte\0v1\0";

/// Empreinte d'un projet de carte et bilan de la lecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EmpreinteContenu {
    /// SHA-256 du format v1.
    pub sha256: [u8; 32],
    /// Nombre de fichiers hachés.
    pub fichiers: u64,
    /// Total des octets hachés (contenu seulement).
    pub octets: u64,
}

impl EmpreinteContenu {
    /// SHA-256 en hexadécimal minuscule (64 caractères), pour les journaux et le protocole.
    pub fn hex(&self) -> String {
        const CHIFFRES: &[u8; 16] = b"0123456789abcdef";
        let mut s = String::with_capacity(64);
        for o in self.sha256 {
            s.push(char::from(CHIFFRES[usize::from(o >> 4)]));
            s.push(char::from(CHIFFRES[usize::from(o & 0xf)]));
        }
        s
    }
}

impl std::fmt::Display for EmpreinteContenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.hex())
    }
}

fn erreur(chemin: &Path, e: impl std::fmt::Display) -> String {
    format!("empreinte : {} : {e}", chemin.display())
}

fn exclu_au_premier_niveau(nom: &str) -> bool {
    DOSSIERS_EXCLUS.iter().any(|d| d.eq_ignore_ascii_case(nom))
}

fn ignore(nom: &str) -> bool {
    NOMS_IGNORES.iter().any(|d| d.eq_ignore_ascii_case(nom))
}

/// Recense les fichiers retenus sous `dossier` (chemin relatif `/`, chemin sur le disque).
fn recenser(
    dossier: &Path,
    relatif: &str,
    profondeur: usize,
    sortie: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    if profondeur > MAX_PROFONDEUR {
        return Err(erreur(dossier, "sous-dossiers trop profonds"));
    }
    for entree in fs::read_dir(dossier).map_err(|e| erreur(dossier, e))? {
        let entree = entree.map_err(|e| erreur(dossier, e))?;
        let chemin = entree.path();
        let nom = entree
            .file_name()
            .into_string()
            .map_err(|_| erreur(&chemin, "nom de fichier non UTF-8"))?;
        if nom.contains('\\') || nom.chars().any(char::is_control) {
            return Err(erreur(&chemin, "nom de fichier non portable"));
        }
        // `file_type` d'une entrée ne suit pas les liens.
        let genre = entree.file_type().map_err(|e| erreur(&chemin, e))?;
        if genre.is_symlink() {
            return Err(erreur(&chemin, "lien symbolique refusé"));
        }
        let rel = if relatif.is_empty() {
            nom.clone()
        } else {
            format!("{relatif}/{nom}")
        };
        if genre.is_dir() {
            if profondeur == 0 && exclu_au_premier_niveau(&nom) {
                continue;
            }
            recenser(&chemin, &rel, profondeur + 1, sortie)?;
        } else if genre.is_file() {
            if ignore(&nom) {
                continue;
            }
            if sortie.len() >= MAX_FICHIERS {
                return Err(erreur(dossier, format!("plus de {MAX_FICHIERS} fichiers")));
            }
            sortie.push((rel, chemin));
        } else {
            return Err(erreur(&chemin, "ni fichier ni dossier"));
        }
    }
    Ok(())
}

/// Calcule l'empreinte du projet de carte `dossier` (format v1, voir le module). Lit chaque fichier retenu une fois,
/// en flux. Erreur explicite (jamais de panique) sur un lien, un nom non portable, un plafond dépassé ou un fichier
/// modifié pendant la lecture.
pub fn empreinte_dossier(dossier: &Path) -> Result<EmpreinteContenu, String> {
    let meta = fs::symlink_metadata(dossier).map_err(|e| erreur(dossier, e))?;
    if meta.file_type().is_symlink() {
        return Err(erreur(dossier, "lien symbolique refusé"));
    }
    if !meta.is_dir() {
        return Err(erreur(dossier, "pas un dossier"));
    }
    let mut fichiers = Vec::new();
    recenser(dossier, "", 0, &mut fichiers)?;
    fichiers.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut sans_casse = BTreeSet::new();
    for (rel, chemin) in &fichiers {
        if !sans_casse.insert(rel.to_ascii_lowercase()) {
            return Err(erreur(chemin, "deux chemins ne diffèrent que par la casse"));
        }
    }
    let mut h = Sha256::new();
    h.update(ENTETE);
    let mut total: u64 = 0;
    let mut tampon = vec![0u8; 1 << 16];
    for (rel, chemin) in &fichiers {
        let mut f = fs::File::open(chemin).map_err(|e| erreur(chemin, e))?;
        let taille = f.metadata().map_err(|e| erreur(chemin, e))?.len();
        total = total
            .checked_add(taille)
            .filter(|t| *t <= MAX_OCTETS)
            .ok_or_else(|| erreur(dossier, format!("plus de {MAX_OCTETS} octets")))?;
        h.update((rel.len() as u64).to_le_bytes());
        h.update(rel.as_bytes());
        h.update(taille.to_le_bytes());
        // Un octet de plus que prévu suffit à voir un fichier qui grandit pendant la lecture.
        let mut lecteur = (&mut f).take(taille + 1);
        let mut lus: u64 = 0;
        loop {
            let n = lecteur.read(&mut tampon).map_err(|e| erreur(chemin, e))?;
            if n == 0 {
                break;
            }
            lus += n as u64;
            if lus > taille {
                break;
            }
            h.update(&tampon[..n]);
        }
        if lus != taille {
            return Err(erreur(chemin, "fichier modifié pendant la lecture"));
        }
    }
    Ok(EmpreinteContenu {
        sha256: h.finalize().into(),
        fichiers: fichiers.len() as u64,
        octets: total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Id;

    fn dossier_test(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcf_empreinte_{nom}_{}", Id::nouveau()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).expect("créer");
        d
    }

    fn ecrire(d: &Path, rel: &str, octets: &[u8]) {
        let p = d.join(rel);
        fs::create_dir_all(p.parent().expect("parent")).expect("dossier");
        fs::write(p, octets).expect("écrire");
    }

    /// Petite carte factice : le contenu ne compte pas, seule l'arborescence.
    fn remplir(d: &Path) {
        ecrire(d, "carte.mcfcarte.json", b"{\"format\":\"x\"}\n");
        ecrire(d, "reseau.json", b"{}");
        ecrire(d, "relief/page_00_00.png", &[0, 1, 2, 255, 7]);
        ecrire(d, "relief/page_01_00.png", &[9; 300]);
        ecrire(d, "batiments/c_001_002.json", b"[]");
    }

    #[test]
    fn valeur_de_reference_du_format_v1() {
        // Même valeur attendue sous Windows (PC) et Linux (CI) : ordre, séparateur et format fixes. Calculée aussi
        // par un script indépendant du format (Python, hashlib), pas par ce code.
        let d = dossier_test("reference");
        remplir(&d);
        let e = empreinte_dossier(&d).expect("empreinte");
        assert_eq!(e.fichiers, 5);
        assert_eq!(e.octets, 15 + 2 + 5 + 300 + 2);
        assert_eq!(e.hex(), VALEUR_REFERENCE_V1);
        let _ = fs::remove_dir_all(&d);
    }

    const VALEUR_REFERENCE_V1: &str = "b8273063daf1ac151a0b003a85a1a4cfbe7412396ad696f011bb55c6c66a495f";

    #[test]
    fn un_octet_change_un_nom_change_un_fichier_ajoute() {
        let d = dossier_test("octet");
        remplir(&d);
        let e0 = empreinte_dossier(&d).expect("empreinte");
        assert_eq!(empreinte_dossier(&d).expect("empreinte"), e0, "stable");
        ecrire(&d, "relief/page_01_00.png", &{
            let mut v = vec![9; 300];
            v[150] = 10;
            v
        });
        let e1 = empreinte_dossier(&d).expect("empreinte");
        assert_ne!(e1.sha256, e0.sha256, "1 octet changé dans 1 fichier");
        ecrire(&d, "relief/page_01_00.png", &[9; 300]);
        assert_eq!(
            empreinte_dossier(&d).expect("empreinte"),
            e0,
            "retour à l'identique"
        );
        fs::rename(d.join("reseau.json"), d.join("reseau2.json")).expect("renommer");
        assert_ne!(
            empreinte_dossier(&d).expect("empreinte").sha256,
            e0.sha256,
            "nom changé"
        );
        fs::rename(d.join("reseau2.json"), d.join("reseau.json")).expect("renommer");
        ecrire(&d, "decor/c_000_000.json", b"");
        let e2 = empreinte_dossier(&d).expect("empreinte");
        assert_ne!(e2.sha256, e0.sha256, "fichier vide ajouté");
        assert_eq!(e2.fichiers, 6);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn exclusions_sans_effet() {
        let d = dossier_test("exclus");
        remplir(&d);
        let e0 = empreinte_dossier(&d).expect("empreinte");
        ecrire(&d, "exports/plan/0_0.png", b"rendu");
        ecrire(&d, "references/r_0123456789abcdef.png", b"calque");
        ecrire(&d, "References/autre.png", b"casse");
        ecrire(&d, "Thumbs.db", b"x");
        ecrire(&d, "relief/desktop.ini", b"x");
        ecrire(&d, "batiments/.DS_Store", b"x");
        fs::create_dir_all(d.join("dossier_vide")).expect("dossier");
        assert_eq!(empreinte_dossier(&d).expect("empreinte"), e0);
        // Un dossier `exports` plus bas n'est pas exclu : seule la racine compte.
        ecrire(&d, "batiments/exports/c.json", b"{}");
        assert_ne!(empreinte_dossier(&d).expect("empreinte").sha256, e0.sha256);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn refus_explicites() {
        let d = dossier_test("refus");
        remplir(&d);
        assert!(empreinte_dossier(&d.join("absent")).is_err());
        assert!(
            empreinte_dossier(&d.join("reseau.json")).is_err(),
            "pas un dossier"
        );
        let mut profond = String::new();
        for _ in 0..=MAX_PROFONDEUR {
            profond.push_str("a/");
        }
        ecrire(&d, &format!("{profond}f"), b"");
        let e = empreinte_dossier(&d).expect_err("trop profond");
        assert!(e.contains("profonds"), "{e}");
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn casse_et_lien_refuses() {
        let d = dossier_test("casse");
        remplir(&d);
        ecrire(&d, "Reseau.json", b"{}");
        let e = empreinte_dossier(&d).expect_err("casse");
        assert!(e.contains("casse"), "{e}");
        fs::remove_file(d.join("Reseau.json")).expect("retirer");
        std::os::unix::fs::symlink(d.join("reseau.json"), d.join("lien.json")).expect("lien");
        let e = empreinte_dossier(&d).expect_err("lien");
        assert!(e.contains("lien"), "{e}");
        let _ = fs::remove_dir_all(&d);
    }
}

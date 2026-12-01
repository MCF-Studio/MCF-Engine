//! Projet de scènes : un dossier dont `scenes/` contient les `*.mcfscene.json`.
//!
//! Toute lecture et écriture passe par un **identifiant de scène** validé ([`id_scene_sur`]) résolu sous
//! `<projet>/scenes/` : aucun chemin ne vient d'un fichier. Les liens symboliques (et jonctions) sont refusés sur tout
//! le trajet, les lectures sont bornées, les écritures validées puis atomiques (fichier temporaire + renommage).
//! Supprimer déplace la scène dans `<projet>/.corbeille/`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::format::{EXTENSION, MAX_OCTETS, MAX_SEGMENTS, Scene, id_scene_sur};

/// Dossier des scènes dans un projet.
pub const DOSSIER_SCENES: &str = "scenes";
/// Dossier de la corbeille dans un projet.
pub const DOSSIER_CORBEILLE: &str = ".corbeille";
/// Profondeur maximale d'instanciation (prefab dans prefab…).
pub const MAX_PROFONDEUR_INSTANCES: usize = 8;
/// Entités au plus une fois toutes les instances dépliées.
pub const MAX_ENTITES_RESOLUES: usize = 100_000;
/// Fichiers de scène listés au plus.
pub const MAX_SCENES: usize = 10_000;

/// Un projet ouvert.
#[derive(Debug, Clone)]
pub struct Projet {
    racine: PathBuf,
}

/// Une scène et toutes les scènes qu'elle instancie (directement ou non), lues et validées.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneResolue {
    /// La scène.
    pub scene: Scene,
    /// Scènes instanciées, par identifiant.
    pub dependances: BTreeMap<String, Scene>,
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

impl Projet {
    /// Ouvre un dossier projet existant (crée `scenes/` s'il manque).
    pub fn ouvrir(racine: impl Into<PathBuf>) -> Result<Self, String> {
        let racine = racine.into();
        let meta = fs::symlink_metadata(&racine).map_err(|e| format!("{} : {e}", racine.display()))?;
        if !meta.is_dir() || est_lien(&meta) {
            return Err(format!("{} : dossier ordinaire attendu", racine.display()));
        }
        let p = Self { racine };
        let scenes = p.dossier_scenes();
        match fs::symlink_metadata(&scenes) {
            Ok(m) if m.is_dir() && !est_lien(&m) => {}
            Ok(_) => return Err(format!("{} : dossier ordinaire attendu", scenes.display())),
            Err(_) => fs::create_dir(&scenes).map_err(|e| format!("{} : {e}", scenes.display()))?,
        }
        Ok(p)
    }

    /// Dossier racine du projet.
    pub fn racine(&self) -> &Path {
        &self.racine
    }

    /// `<projet>/scenes`.
    pub fn dossier_scenes(&self) -> PathBuf {
        self.racine.join(DOSSIER_SCENES)
    }

    /// Chemin du fichier d'une scène (identifiant validé). Aucun lien symbolique accepté entre `scenes/` et le
    /// fichier.
    pub fn chemin(&self, id: &str) -> Result<PathBuf, String> {
        if !id_scene_sur(id) {
            return Err(format!(
                "identifiant de scène invalide : « {id} » (a-z, 0-9, _, - et /)"
            ));
        }
        let mut p = self.dossier_scenes();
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

    /// La scène existe.
    pub fn existe(&self, id: &str) -> bool {
        self.chemin(id).is_ok_and(|p| p.is_file())
    }

    /// Identifiants de toutes les scènes du projet, triés. Ignore les fichiers d'un autre type, les noms invalides,
    /// les liens symboliques et les dossiers cachés.
    pub fn lister(&self) -> Result<Vec<String>, String> {
        let mut ids = Vec::new();
        let mut pile = vec![(self.dossier_scenes(), String::new(), 0usize)];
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
                    if profondeur + 1 < MAX_SEGMENTS && !nom.starts_with('.') {
                        pile.push((entree.path(), format!("{prefixe}{nom}/"), profondeur + 1));
                    }
                } else if let Some(base) = nom.strip_suffix(EXTENSION) {
                    let id = format!("{prefixe}{base}");
                    if id_scene_sur(&id) {
                        ids.push(id);
                        if ids.len() > MAX_SCENES {
                            return Err(format!("trop de scènes dans le projet (max {MAX_SCENES})"));
                        }
                    }
                }
            }
        }
        ids.sort();
        Ok(ids)
    }

    /// Lit et valide une scène (fichier ordinaire, taille contrôlée avant la lecture, lecture bornée).
    pub fn lire(&self, id: &str) -> Result<Scene, String> {
        let chemin = self.chemin(id)?;
        let meta = fs::symlink_metadata(&chemin).map_err(|e| format!("scène « {id} » : {e}"))?;
        if !meta.is_file() || est_lien(&meta) {
            return Err(format!("scène « {id} » : fichier ordinaire attendu"));
        }
        if meta.len() > MAX_OCTETS {
            return Err(format!(
                "scène « {id} » : fichier trop gros (max {MAX_OCTETS} octets)"
            ));
        }
        let mut octets = Vec::with_capacity(meta.len() as usize);
        fs::File::open(&chemin)
            .and_then(|f| f.take(MAX_OCTETS + 1).read_to_end(&mut octets))
            .map_err(|e| format!("scène « {id} » : {e}"))?;
        let texte = String::from_utf8(octets).map_err(|_| format!("scène « {id} » : UTF-8 invalide"))?;
        Scene::depuis_json(&texte).map_err(|e| format!("scène « {id} » : {e}"))
    }

    /// Valide puis écrit atomiquement une scène (dossiers intermédiaires créés).
    pub fn ecrire(&self, id: &str, scene: &Scene) -> Result<(), String> {
        let texte = scene.vers_json()?;
        let chemin = self.chemin(id)?;
        if let Some(parent) = chemin.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{} : {e}", parent.display()))?;
            // Recontrôle après création : aucun segment ne doit être un lien.
            self.chemin(id)?;
        }
        ecrire_atomique(&chemin, texte.as_bytes())
    }

    /// Crée une scène vide (refuse d'écraser).
    pub fn creer(&self, id: &str, nom: &str) -> Result<Scene, String> {
        if self.existe(id) {
            return Err(format!("la scène « {id} » existe déjà"));
        }
        let s = Scene::nouvelle(nom);
        self.ecrire(id, &s)?;
        Ok(s)
    }

    /// Copie une scène sous un autre identifiant (refuse d'écraser).
    pub fn dupliquer(&self, source: &str, cible: &str) -> Result<(), String> {
        if self.existe(cible) {
            return Err(format!("la scène « {cible} » existe déjà"));
        }
        let s = self.lire(source)?;
        self.ecrire(cible, &s)
    }

    /// Scènes du projet qui instancient `id` directement.
    pub fn utilisateurs(&self, id: &str) -> Result<Vec<String>, String> {
        let mut v = Vec::new();
        for autre in self.lister()? {
            if autre != id
                && let Ok(s) = self.lire(&autre)
                && s.entites.iter().any(|e| e.instance.as_deref() == Some(id))
            {
                v.push(autre);
            }
        }
        Ok(v)
    }

    /// Renomme une scène (refuse d'écraser) et met à jour les instances dans les autres scènes du projet.
    /// Rend la liste des scènes mises à jour.
    pub fn renommer(&self, ancien: &str, nouveau: &str) -> Result<Vec<String>, String> {
        if ancien == nouveau {
            return Ok(Vec::new());
        }
        if self.existe(nouveau) {
            return Err(format!("la scène « {nouveau} » existe déjà"));
        }
        let mut scene = self.lire(ancien)?;
        // Une scène qui s'instancie elle-même est refusée à la résolution ; on la met à jour comme les autres.
        for e in &mut scene.entites {
            if e.instance.as_deref() == Some(ancien) {
                e.instance = Some(nouveau.to_owned());
            }
        }
        let utilisateurs = self.utilisateurs(ancien)?;
        self.ecrire(nouveau, &scene)?;
        fs::remove_file(self.chemin(ancien)?).map_err(|e| format!("scène « {ancien} » : {e}"))?;
        let mut faits = Vec::new();
        for u in utilisateurs {
            let mut s = self.lire(&u)?;
            for e in &mut s.entites {
                if e.instance.as_deref() == Some(ancien) {
                    e.instance = Some(nouveau.to_owned());
                }
            }
            self.ecrire(&u, &s)?;
            faits.push(u);
        }
        Ok(faits)
    }

    /// Déplace une scène dans `<projet>/.corbeille/`. Refusé si une autre scène l'instancie. Rend le chemin dans la
    /// corbeille.
    pub fn supprimer(&self, id: &str) -> Result<PathBuf, String> {
        let utilisateurs = self.utilisateurs(id)?;
        if !utilisateurs.is_empty() {
            return Err(format!(
                "« {id} » est utilisée comme prefab par : {}",
                utilisateurs.join(", ")
            ));
        }
        let chemin = self.chemin(id)?;
        if !chemin.is_file() {
            return Err(format!("scène « {id} » introuvable"));
        }
        let corbeille = self.racine.join(DOSSIER_CORBEILLE);
        fs::create_dir_all(&corbeille).map_err(|e| format!("{} : {e}", corbeille.display()))?;
        let horodatage = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let cible = corbeille.join(format!("{}-{horodatage}{EXTENSION}", id.replace('/', "__")));
        fs::rename(&chemin, &cible).map_err(|e| format!("scène « {id} » : {e}"))?;
        Ok(cible)
    }

    /// Lit une scène et toutes ses dépendances.
    pub fn resoudre(&self, id: &str) -> Result<SceneResolue, String> {
        let scene = self.lire(id)?;
        let dependances = self.dependances(&scene, Some(id))?;
        Ok(SceneResolue { scene, dependances })
    }

    /// Lit (depuis le disque) toutes les scènes instanciées par `scene`, directement ou non. `id` est l'identifiant
    /// de `scene` s'il en a un (scène en cours d'édition) : une instance de soi-même est alors un cycle.
    /// Refuse les cycles, une profondeur supérieure à [`MAX_PROFONDEUR_INSTANCES`] et plus de
    /// [`MAX_ENTITES_RESOLUES`] entités une fois tout déplié.
    pub fn dependances(&self, scene: &Scene, id: Option<&str>) -> Result<BTreeMap<String, Scene>, String> {
        let mut lues: BTreeMap<String, Scene> = BTreeMap::new();
        let mut chemin: Vec<String> = id.map(str::to_owned).into_iter().collect();
        let mut hauteurs = BTreeMap::new();
        self.visiter(scene, &mut chemin, &mut lues, &mut hauteurs)?;
        let mut memo = BTreeMap::new();
        let total = compter(scene, &lues, &mut memo);
        if total > MAX_ENTITES_RESOLUES {
            return Err(format!(
                "scène trop grosse une fois les prefabs dépliés ({total} entités, max {MAX_ENTITES_RESOLUES})"
            ));
        }
        Ok(lues)
    }

    /// Parcourt les dépendances de `scene` ; rend sa hauteur (niveaux d'instances sous elle). Une scène déjà
    /// entièrement parcourue n'est pas relue : sa hauteur suffit pour contrôler la profondeur (un cycle passant par
    /// elle aurait été trouvé lors de son premier parcours).
    fn visiter(
        &self,
        scene: &Scene,
        chemin: &mut Vec<String>,
        lues: &mut BTreeMap<String, Scene>,
        hauteurs: &mut BTreeMap<String, usize>,
    ) -> Result<usize, String> {
        let mut hauteur = 0;
        for dep in scene.dependances() {
            if chemin.contains(&dep) {
                chemin.push(dep);
                return Err(format!("cycle de prefabs : {}", chemin.join(" → ")));
            }
            let h = match hauteurs.get(&dep) {
                Some(h) => *h,
                None => {
                    if chemin.len() >= MAX_PROFONDEUR_INSTANCES {
                        return Err(format!(
                            "prefabs imbriqués trop profondément (max {MAX_PROFONDEUR_INSTANCES}) : {} → {dep}",
                            chemin.join(" → ")
                        ));
                    }
                    let s = self.lire(&dep)?;
                    chemin.push(dep.clone());
                    let h = self.visiter(&s, chemin, lues, hauteurs)?;
                    chemin.pop();
                    lues.insert(dep.clone(), s);
                    hauteurs.insert(dep.clone(), h);
                    h
                }
            };
            if chemin.len() + 1 + h > MAX_PROFONDEUR_INSTANCES {
                return Err(format!(
                    "prefabs imbriqués trop profondément (max {MAX_PROFONDEUR_INSTANCES}) sous « {dep} »"
                ));
            }
            hauteur = hauteur.max(h + 1);
        }
        Ok(hauteur)
    }
}

/// Nombre d'entités une fois les instances dépliées (saturé).
fn compter(scene: &Scene, lues: &BTreeMap<String, Scene>, memo: &mut BTreeMap<String, usize>) -> usize {
    let mut n = scene.entites.len();
    for e in &scene.entites {
        if let Some(dep) = &e.instance {
            let m = match memo.get(dep) {
                Some(m) => *m,
                None => {
                    let m = lues.get(dep).map_or(0, |s| compter(s, lues, memo));
                    memo.insert(dep.clone(), m);
                    m
                }
            };
            n = n.saturating_add(m);
        }
    }
    n
}

/// Écrit dans un fichier temporaire voisin puis le renomme : le fichier d'origine reste intact en cas d'échec.
pub fn ecrire_atomique(chemin: &Path, octets: &[u8]) -> Result<(), String> {
    let nom = chemin
        .file_name()
        .ok_or_else(|| format!("{} : nom de fichier attendu", chemin.display()))?
        .to_string_lossy()
        .into_owned();
    let temporaire = chemin.with_file_name(format!(".{nom}.{}.tmp", std::process::id()));
    let ecrire = || -> std::io::Result<()> {
        let mut f = fs::File::create(&temporaire)?;
        f.write_all(octets)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temporaire, chemin)
    };
    ecrire().map_err(|e| {
        let _ = fs::remove_file(&temporaire);
        format!("{} : écriture impossible ({e})", chemin.display())
    })
}

//! « Publier sur le jeu » (consigne C-2026-12-12-E3, étape 1 ; voie directe : C-2026-12-15-E8) : envoie la carte
//! ouverte au dépôt du jeu par un commit direct sur `main` (règle du 2026-12-14 : pas de PR pour le travail interne).
//!
//! Déroulé (bouton de l'étape Exporter) :
//! 1. l'éditeur enregistre la carte ;
//! 2. un fil de fond prépare un **worktree dédié** du dépôt du jeu, créé depuis `origin/main` (jamais la copie de
//!    travail de l'utilisateur, souvent sur une autre branche) : `<dépôt>-publication`, à côté du dépôt ;
//! 3. il lit la carte publiée (`origin/main:carte`), puis la remplace par la carte enregistrée (sans `exports/` ni
//!    `references/`, que le jeu ne lit pas). Avant la copie : fichiers de `carte/` changés sur `main` du jeu depuis
//!    la base du disque ([`base_du_disque`], [`changements_du_jeu`]). Le disque a encore l'ancienne version = refus
//!    (publier effacerait le changement du jeu) ; changé des deux côtés = confirmation avec la liste ;
//! 4. il valide la copie **comme le jeu** : `mcf_monde::Monde::ouvrir` (qui passe par `Carte::ouvrir_pour_jeu`), avec
//!    la racine des collisions des bâtiments modélisés (`assets/batiments_col`) du même `origin/main`, contrôlée avec
//!    les règles du jeu ([`verifier_racine_collisions`]), et le catalogue `assets/bibliotheque.json` (chaque objet de
//!    décor doit y exister) ;
//!    Les plantes de la végétation (biomes) doivent être dans la bibliothèque de l'éditeur, sous
//!    [`DOSSIER_PLANTES`] : celles qui manquent au catalogue du jeu y sont ajoutées ([`completer_catalogue`],
//!    consigne de Boss du 2026-12-16). Tous les fichiers que la carte utilise (plantes et LOD, modèles des fiches
//!    de bâtiments et du décor avec leurs fichiers externes, textures des blocs) doivent exister dans l'éditeur
//!    ([`livrer`]) : sinon refus avec la liste, pas de publication partielle (C-2026-12-16-E2) ;
//! 5. il compare les objets (décor, bâtiments, marqueurs) à la carte publiée. Plus de [`SEUIL_RETRAITS`] objets
//!    retirés : l'éditeur demande une confirmation avec la liste (règle de la carte : contrôle des suppressions) ;
//! 6. il copie les fichiers que la carte utilise dans `assets/` du dépôt du jeu, hors git ([`copier_livraison`]),
//!    puis il commite (carte et catalogue) dans le worktree et pousse sur `main` ([`pousser_direct`]). Si `main`
//!    a bougé : `fetch`, puis `rebase` seulement si les chemins lus par la validation ([`CHEMINS_VALIDES`]) n'ont
//!    pas changé ; sinon refus avec un message, rien n'est forcé. L'éditeur affiche le SHA poussé ([`message_direct`]).
//!    Avec [`VARIABLE_PR`]`=1` : ancienne voie, branche `carte/publication-<horodatage UTC>` et PR (`gh`).
//!
//! Aucune clé de signature ici : la mise en ligne sur le serveur reste dans la chaîne signée du jeu (`publier-maj`,
//! par Boss). `git` doit être installé et connecté (compte qui peut pousser sur `main` du jeu) ; `gh` seulement pour
//! la voie PR.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, mpsc};

use bevy_egui::egui;
use mcf_carte::{Carte, Id};

use super::{Edition, Projet};

/// Dépôt GitHub du jeu (PR ouvertes par `gh`, voie PR seulement).
pub const DEPOT_GITHUB_JEU: &str = "MCF-Studio/MCF-Remember-this-life";
/// Variable d'environnement : `1` = ancienne voie par PR. Sinon : commit direct sur `main` du jeu.
pub const VARIABLE_PR: &str = "MCF_PUBLICATION_PR";
/// Chemins du jeu lus par la validation (carte, racine des collisions, catalogue). Si `origin/main` les change
/// après la validation, la publication est refusée : la validation ne vaut plus.
pub const CHEMINS_VALIDES: [&str; 3] = ["carte", "assets/batiments_col", "assets/bibliotheque.json"];
/// Envois tentés au plus (un `rebase` entre deux envois refusés parce que `main` a bougé).
const ENVOIS_MAX: usize = 3;
/// Rappel affiché après une publication directe.
pub const NOTE_SERVEUR: &str = "la mise à jour du serveur se fait avec publier-maj (Boss)";
/// Au-delà de ce nombre d'objets retirés, la publication attend une confirmation.
pub const SEUIL_RETRAITS: usize = 20;
/// Variable d'environnement : dossier du dépôt du jeu (sinon : dossier parent de la carte qui contient `.git`).
pub const VARIABLE_DEPOT: &str = "MCF_DEPOT_JEU";
/// Dossier de la carte dans le dépôt du jeu.
const DOSSIER_CARTE: &str = "carte";
/// Le jeu lit les fondations des bâtiments (format `mcfbatiments` v3, `mcf/docs/fondations-batiments.md`). Tant que
/// c'est faux, une carte avec des fondations est refusée : le jeu montrerait le bâtiment sans sa fondation (défaut
/// visible). Passer à `true` quand Game a monté le moteur avec l'étape F2 (avis de Boss).
pub const JEU_LIT_FONDATIONS: bool = false;

/// Refus de publication d'une carte dont des bâtiments ont une fondation, tant que le jeu ne les lit pas.
fn refus_fondations(carte: &Carte, jeu_lit_fondations: bool) -> Option<String> {
    let n = carte.batiments.values().filter(|b| b.fondation.is_some()).count();
    (n > 0 && !jeu_lit_fondations).then(|| {
        format!(
            "la carte contient {n} bâtiment(s) avec fondation : le jeu ne lit pas encore les fondations, \
             publication refusée (retirer les fondations, ou attendre la mise à jour du moteur du jeu)"
        )
    })
}
/// Dossiers du projet de carte que le jeu ne lit pas (`Carte::ouvrir_pour_jeu`) : jamais publiés.
const DOSSIERS_EXCLUS: [&str; 2] = ["exports", "references"];
/// Retraits listés au plus dans la PR (le nombre total est toujours donné).
const RETRAITS_LISTES_MAX: usize = 200;

// Règles de la racine des collisions : copie de `rtl_noyau::terrain` (dépôt du jeu, décision de Boss du 2026-12-10).
// Le moteur ne peut pas dépendre du jeu : garder ces valeurs égales à celles du jeu.
const DOSSIER_COLLISIONS: &str = "batiments_col";
const COLLISION_FICHIER_MAX: u64 = 512 * 1024;
const COLLISIONS_MAX: u64 = 4 * 1024 * 1024;
const COLLISIONS_FICHIERS_MAX: usize = 1024;
const COLLISIONS_PROFONDEUR_MAX: usize = 8;

/// Objets d'une carte, par genre, pour comparer deux versions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inventaire {
    /// Décor : identifiant → modèle de la bibliothèque.
    pub decor: BTreeMap<Id, String>,
    /// Bâtiments.
    pub batiments: BTreeSet<Id>,
    /// Marqueurs : identifiant → nom affiché.
    pub marqueurs: BTreeMap<Id, String>,
}

impl Inventaire {
    /// Inventaire d'une carte ouverte.
    pub fn depuis(carte: &Carte) -> Self {
        Self {
            decor: carte
                .decor
                .iter()
                .map(|(id, o)| (*id, o.modele.clone()))
                .collect(),
            batiments: carte.batiments.keys().copied().collect(),
            marqueurs: carte
                .paysage
                .marqueurs
                .iter()
                .map(|(id, m)| (*id, m.nom.clone()))
                .collect(),
        }
    }
}

/// Écart d'un genre d'objets entre la carte publiée et la nouvelle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ecart {
    /// Genre (« décor », « bâtiments », « marqueurs »).
    pub genre: &'static str,
    /// Objets ajoutés.
    pub ajoutes: usize,
    /// Objets retirés, décrits (identifiant et modèle ou nom).
    pub retires: Vec<String>,
}

/// Écarts par genre, de `ancienne` (publiée) à `nouvelle`.
pub fn ecarts(ancienne: &Inventaire, nouvelle: &Inventaire) -> Vec<Ecart> {
    fn compter<V>(
        genre: &'static str,
        a: &BTreeMap<Id, V>,
        n: &BTreeMap<Id, V>,
        decrire: impl Fn(&Id, &V) -> String,
    ) -> Ecart {
        Ecart {
            genre,
            ajoutes: n.keys().filter(|id| !a.contains_key(id)).count(),
            retires: a
                .iter()
                .filter(|(id, _)| !n.contains_key(id))
                .map(|(id, v)| decrire(id, v))
                .collect(),
        }
    }
    let bat = |s: &BTreeSet<Id>| s.iter().map(|id| (*id, ())).collect::<BTreeMap<_, _>>();
    vec![
        compter("décor", &ancienne.decor, &nouvelle.decor, |id, m| {
            format!("décor {id} ({m})")
        }),
        compter(
            "bâtiments",
            &bat(&ancienne.batiments),
            &bat(&nouvelle.batiments),
            |id, _| format!("bâtiment {id}"),
        ),
        compter(
            "marqueurs",
            &ancienne.marqueurs,
            &nouvelle.marqueurs,
            |id, nom| format!("marqueur {id} (« {nom} »)"),
        ),
    ]
}

/// Modèles de décor de la carte absents du catalogue du jeu (triés, sans doublon).
pub fn modeles_absents(inventaire: &Inventaire, catalogue: &BTreeSet<String>) -> Vec<String> {
    inventaire
        .decor
        .values()
        .filter(|m| !catalogue.contains(*m))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Identifiants des modèles de `<assets>/bibliotheque.json`, lu comme le jeu (`rtl_noyau::bibliotheque`) : fichier
/// ordinaire de 8 Mo au plus, contenu validé par `mcf_carte`.
pub fn lire_catalogue_jeu(assets: &Path) -> Result<BTreeSet<String>, String> {
    let chemin = assets.join(mcf_monde::FICHIER_BIBLIOTHEQUE);
    let meta = std::fs::symlink_metadata(&chemin).map_err(|e| format!("{} : {e}", chemin.display()))?;
    if !meta.is_file() || meta.len() > mcf_carte::bibliotheque::MAX_OCTETS {
        return Err(format!(
            "{} : fichier ordinaire de 8 Mo au plus attendu",
            chemin.display()
        ));
    }
    let texte = std::fs::read_to_string(&chemin).map_err(|e| format!("{} : {e}", chemin.display()))?;
    let biblio = mcf_carte::Bibliotheque::depuis_json(&texte)?;
    Ok(biblio
        .sections
        .iter()
        .flat_map(|s| &s.familles)
        .flat_map(|f| &f.objets)
        .map(|o| o.id.clone())
        .collect())
}

/// Contrôle la racine des collisions avec les règles du jeu (`rtl_noyau::terrain::empreinte_collisions`, sans le
/// hachage) : dossier réel ; seulement des dossiers (profondeur ≤ 8) et des fichiers `.glb`, `.json` ou `.md` ; noms
/// UTF-8 ; au plus 1 024 fichiers `.glb` / `.json`, 512 Kio par fichier, 4 Mio en tout.
pub fn verifier_racine_collisions(racine: &Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(racine)
        .map_err(|e| format!("racine des collisions absente : {} ({e})", racine.display()))?;
    if !meta.is_dir() {
        return Err(format!(
            "racine des collisions : {} n'est pas un dossier",
            racine.display()
        ));
    }
    let mut fichiers = 0usize;
    let mut total = 0u64;
    let mut a_lire = vec![(racine.to_path_buf(), 0usize)];
    while let Some((dossier, profondeur)) = a_lire.pop() {
        let entrees = std::fs::read_dir(&dossier)
            .map_err(|e| format!("racine des collisions : {} ({e})", dossier.display()))?;
        for entree in entrees {
            let entree = entree.map_err(|e| format!("racine des collisions : {e}"))?;
            let chemin = entree.path();
            let nom = entree
                .file_name()
                .into_string()
                .map_err(|_| format!("racine des collisions : nom non UTF-8 dans {}", dossier.display()))?;
            let genre = entree
                .file_type()
                .map_err(|e| format!("{} : {e}", chemin.display()))?;
            if genre.is_dir() && profondeur < COLLISIONS_PROFONDEUR_MAX {
                a_lire.push((chemin, profondeur + 1));
            } else if genre.is_file() && nom.ends_with(".md") {
                continue;
            } else if genre.is_file() && (nom.ends_with(".glb") || nom.ends_with(".json")) {
                fichiers += 1;
                if fichiers > COLLISIONS_FICHIERS_MAX {
                    return Err(format!(
                        "racine des collisions : plus de {COLLISIONS_FICHIERS_MAX} fichiers"
                    ));
                }
                let taille = entree
                    .metadata()
                    .map_err(|e| format!("{} : {e}", chemin.display()))?
                    .len();
                if taille > COLLISION_FICHIER_MAX {
                    return Err(format!(
                        "racine des collisions : {} dépasse {COLLISION_FICHIER_MAX} octets",
                        chemin.display()
                    ));
                }
                total += taille;
                if total > COLLISIONS_MAX {
                    return Err(format!(
                        "racine des collisions : plus de {COLLISIONS_MAX} octets en tout"
                    ));
                }
            } else {
                return Err(format!(
                    "racine des collisions : {} refusé (lien, trop profond, fichier spécial ou extension)",
                    chemin.display()
                ));
            }
        }
    }
    Ok(())
}

/// Dossier du dépôt du jeu : la variable [`VARIABLE_DEPOT`], sinon le premier parent de la carte qui contient
/// `.git` et `assets/bibliotheque.json`.
pub fn trouver_depot(dossier_carte: Option<&Path>, variable: Option<String>) -> Option<PathBuf> {
    if let Some(v) = variable.filter(|v| !v.trim().is_empty()) {
        return Some(PathBuf::from(v.trim()));
    }
    dossier_carte?
        .ancestors()
        .skip(1)
        .find(|d| d.join(".git").exists() && d.join("assets").join(mcf_monde::FICHIER_BIBLIOTHEQUE).is_file())
        .map(Path::to_path_buf)
}

/// Worktree dédié à la publication : `<dépôt>-publication`, à côté du dépôt.
pub fn dossier_worktree(depot: &Path) -> PathBuf {
    let nom = depot
        .file_name()
        .map_or_else(|| "jeu".into(), |n| n.to_string_lossy().into_owned());
    depot.with_file_name(format!("{nom}-publication"))
}

/// Horodatage UTC `AAAAMMJJ-HHMMSS` d'un nombre de secondes depuis 1970 (calendrier grégorien).
pub fn horodatage(secondes: u64) -> String {
    let jours = (secondes / 86_400) as i64;
    let s = secondes % 86_400;
    // Jours depuis 1970-01-01 → date civile (algorithme de H. Hinnant).
    let z = jours + 719_468;
    let ere = z.div_euclid(146_097);
    let doe = z - ere * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let jour = doy - (153 * mp + 2) / 5 + 1;
    let mois = if mp < 10 { mp + 3 } else { mp - 9 };
    let annee = yoe + ere * 400 + i64::from(mois <= 2);
    format!(
        "{annee:04}{mois:02}{jour:02}-{:02}{:02}{:02}",
        s / 3_600,
        (s / 60) % 60,
        s % 60
    )
}

/// Remplace le contenu de `cible` par celui de `source`, sans [`DOSSIERS_EXCLUS`] à la racine. Refuse les liens
/// symboliques et les fichiers spéciaux (rien n'est suivi hors du projet).
pub fn copier_carte(source: &Path, cible: &Path) -> Result<u64, String> {
    if cible.exists() {
        std::fs::remove_dir_all(cible).map_err(|e| format!("{} : {e}", cible.display()))?;
    }
    let mut copies = 0u64;
    let mut a_copier = vec![(source.to_path_buf(), cible.to_path_buf(), true)];
    while let Some((de, vers, racine)) = a_copier.pop() {
        std::fs::create_dir_all(&vers).map_err(|e| format!("{} : {e}", vers.display()))?;
        for entree in std::fs::read_dir(&de).map_err(|e| format!("{} : {e}", de.display()))? {
            let entree = entree.map_err(|e| format!("{} : {e}", de.display()))?;
            let nom = entree.file_name();
            let chemin = entree.path();
            let genre = entree
                .file_type()
                .map_err(|e| format!("{} : {e}", chemin.display()))?;
            if genre.is_dir() {
                if racine && DOSSIERS_EXCLUS.iter().any(|x| nom.as_os_str() == *x) {
                    continue;
                }
                a_copier.push((chemin, vers.join(&nom), false));
            } else if genre.is_file() {
                std::fs::copy(&chemin, vers.join(&nom)).map_err(|e| format!("{} : {e}", chemin.display()))?;
                copies += 1;
            } else {
                return Err(format!("{} : lien ou fichier spécial refusé", chemin.display()));
            }
        }
    }
    Ok(copies)
}

/// Dossier des plantes, dans la bibliothèque de l'éditeur comme dans `assets` du jeu (hors dépôt du jeu, voir son
/// `.gitignore`). Seuls les modèles de ce dossier sont publiés.
pub const DOSSIER_PLANTES: &str = "props/07_Campagne_Nature";
/// Section du catalogue du jeu qui reçoit les plantes.
const SECTION_NATURE: (&str, &str, &str) = ("nature", "Campagne et nature", "🌲");
/// Famille du catalogue du jeu qui reçoit les plantes ajoutées par la publication.
const FAMILLE_PUBLIEE: (&str, &str) = ("rtl_plantes_publiees", "Plantes publiées par l'éditeur");

/// Modèles des plantes de la végétation (biomes peints) : identifiants du catalogue.
pub fn modeles_plantes(v: &mcf_vegetation::VegetationCarte) -> BTreeSet<String> {
    v.biomes
        .values()
        .flat_map(|b| &b.biome.strates)
        .flat_map(|s| &s.plantes)
        .map(|p| p.modele.clone())
        .collect()
}

/// Plantes à publier : catalogue du jeu complété, fichiers à copier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlantesPubliees {
    /// Identifiants ajoutés au catalogue du jeu.
    pub ajoutees: Vec<String>,
    /// Modèles (relatifs à la bibliothèque) des plantes utilisées, LOD non compris.
    pub fichiers: Vec<String>,
}

/// Complète le catalogue du jeu avec les plantes `modeles` prises dans le catalogue de l'éditeur (mêmes identifiant,
/// nom, fichier, mots). Refus (liste des erreurs) : plante absente de l'éditeur, fichier hors de [`DOSSIER_PLANTES`]
/// ou chemin non sûr, même identifiant avec un autre fichier dans le jeu, catalogue final invalide. Le catalogue
/// du jeu n'est modifié qu'en cas de succès.
pub fn completer_catalogue(
    jeu: &mut mcf_carte::bibliotheque::Bibliotheque,
    editeur: &mcf_carte::bibliotheque::Bibliotheque,
    modeles: &BTreeSet<String>,
) -> Result<PlantesPubliees, Vec<String>> {
    completer_catalogue_avec(jeu, editeur, modeles, &AJOUT_PLANTES)
}

/// Section « Décor publié » du catalogue du jeu : `(id, nom, icône)`.
const SECTION_DECOR: (&str, &str, &str) = ("decor_publie", "Décor publié", "🪑");
/// Famille où l'éditeur ajoute les modèles de décor publiés.
const FAMILLE_DECOR_PUBLIEE: (&str, &str) = ("rtl_decor_publie", "Décor publié par l'éditeur");

/// Genre de modèles ajoutés au catalogue du jeu par la publication.
struct GenreAjout {
    /// Nom dans les messages (« plante », « modèle de décor »).
    nom: &'static str,
    /// « absente » ou « absent », accordé à `nom`.
    absent: &'static str,
    /// Dossier obligatoire du fichier (relatif à la bibliothèque), `None` : tout chemin sûr de la bibliothèque.
    dossier: Option<&'static str>,
    /// Section du catalogue du jeu `(id, nom, icône)`.
    section: (&'static str, &'static str, &'static str),
    /// Famille du catalogue du jeu `(id, nom)`.
    famille: (&'static str, &'static str),
}

const AJOUT_PLANTES: GenreAjout = GenreAjout {
    nom: "plante",
    absent: "absente",
    dossier: Some(DOSSIER_PLANTES),
    section: SECTION_NATURE,
    famille: FAMILLE_PUBLIEE,
};

const AJOUT_DECOR: GenreAjout = GenreAjout {
    nom: "modèle de décor",
    absent: "absent",
    dossier: None,
    section: SECTION_DECOR,
    famille: FAMILLE_DECOR_PUBLIEE,
};

/// Complète le catalogue du jeu avec les modèles de décor `modeles` de la carte pris dans le catalogue validé de
/// l'éditeur (C-2026-12-18-E5 : l'export refusait « hospital_cross », la croix d'hôpital, présente dans
/// l'éditeur mais pas dans le catalogue du jeu, 72 modèles contre 1 326). Mêmes refus que
/// [`completer_catalogue`] : modèle absent de l'éditeur, chemin non sûr, même identifiant avec un autre fichier dans
/// le jeu, catalogue final invalide. Le catalogue du jeu n'est modifié qu'en cas de succès.
pub fn completer_catalogue_decor(
    jeu: &mut mcf_carte::bibliotheque::Bibliotheque,
    editeur: &mcf_carte::bibliotheque::Bibliotheque,
    modeles: &BTreeSet<String>,
) -> Result<PlantesPubliees, Vec<String>> {
    completer_catalogue_avec(jeu, editeur, modeles, &AJOUT_DECOR)
}

fn completer_catalogue_avec(
    jeu: &mut mcf_carte::bibliotheque::Bibliotheque,
    editeur: &mcf_carte::bibliotheque::Bibliotheque,
    modeles: &BTreeSet<String>,
    genre: &GenreAjout,
) -> Result<PlantesPubliees, Vec<String>> {
    use mcf_carte::bibliotheque::{FamilleObjets, Section, chemin_sur};
    let mut erreurs = Vec::new();
    let mut resultat = PlantesPubliees::default();
    let mut nouveaux = Vec::new();
    let nom = genre.nom;
    let prefixe = genre.dossier.map(|d| format!("{d}/"));
    for m in modeles {
        let Some(o) = editeur.chercher_id(m) else {
            erreurs.push(format!(
                "{nom} « {m} » {} de la bibliothèque de l'éditeur",
                genre.absent
            ));
            continue;
        };
        let dans_le_dossier = prefixe.as_ref().is_none_or(|p| o.fichier.starts_with(p.as_str()));
        if !dans_le_dossier || !chemin_sur(&o.fichier) {
            erreurs.push(match genre.dossier {
                Some(d) => format!(
                    "{nom} « {m} » : fichier « {} » hors de {d}/ ou chemin refusé",
                    o.fichier
                ),
                None => format!("{nom} « {m} » : fichier « {} » : chemin refusé", o.fichier),
            });
            continue;
        }
        match jeu.chercher_id(m) {
            Some(j) if j.fichier == o.fichier => {}
            Some(j) => {
                erreurs.push(format!(
                    "{nom} « {m} » : le jeu a déjà cet identifiant avec un autre fichier (« {} »)",
                    j.fichier
                ));
                continue;
            }
            None => nouveaux.push(o.clone()),
        }
        resultat.fichiers.push(o.fichier.clone());
    }
    if !erreurs.is_empty() {
        return Err(erreurs);
    }
    if nouveaux.is_empty() {
        return Ok(resultat);
    }
    let mut complete = jeu.clone();
    let (sid, snom, sicone) = genre.section;
    let s = match complete.sections.iter().position(|s| s.id == sid) {
        Some(i) => i,
        None => {
            complete.sections.push(Section {
                id: sid.into(),
                nom: snom.into(),
                icone: sicone.into(),
                familles: Vec::new(),
            });
            complete.sections.len() - 1
        }
    };
    let familles = &mut complete.sections[s].familles;
    let (fid, fnom) = genre.famille;
    let f = match familles.iter().position(|f| f.id == fid) {
        Some(i) => i,
        None => {
            familles.push(FamilleObjets {
                id: fid.into(),
                nom: fnom.into(),
                objets: Vec::new(),
            });
            familles.len() - 1
        }
    };
    resultat.ajoutees = nouveaux.iter().map(|o| o.id.clone()).collect();
    familles[f].objets.extend(nouveaux);
    complete
        .valider()
        .map_err(|e| vec![format!("catalogue du jeu complété invalide : {e}")])?;
    *jeu = complete;
    Ok(resultat)
}

/// Fichiers d'une plante présents dans `source` : le modèle, puis ses niveaux `_LOD1` et `_LOD2` s'ils existent.
pub fn fichiers_plante(source: &Path, fichier: &str) -> Vec<String> {
    let mut v = vec![fichier.to_owned()];
    v.extend(
        (1..=2)
            .filter_map(|n| mcf_monde::rendu::nature::chemin_lod(fichier, n))
            .filter(|l| source.join(l).is_file()),
    );
    v
}

/// Taille maximale d'un fichier livré au jeu (un modèle de bâtiment peut dépasser 75 Mo).
const MAX_OCTETS_LIVRE: u64 = 256 * 1024 * 1024;
/// Dossier des modèles de bâtiments dans `assets` (éditeur et jeu : `ReglagesBati::dossier_batiments`).
const DOSSIER_BATIMENTS: &str = "batiments";
/// Textures des blocs dans `assets` de l'éditeur (`ReglagesBati::dossier_textures` de l'éditeur).
const TEXTURES_EDITEUR: &str = "textures";
/// Textures des blocs dans `assets` du jeu (`DOSSIER_TEXTURES_BATI` du jeu).
const TEXTURES_JEU: &str = "textures/bati";
/// Rôles des textures des blocs (façade, toit, béton des fondations) et cartes de chaque rôle.
const ROLES_BATI: [&str; 3] = ["facade", "toit", "fondation"];
/// Cartes de chaque rôle (`<role>/<carte>.png`).
const CARTES_BATI: [&str; 3] = ["diff", "nor_gl", "arm"];
/// Fichier, dans le dossier git commun du dépôt du jeu, qui garde le SHA de la dernière publication directe.
const FICHIER_DERNIERE: &str = "mcf-publication-derniere";

/// Un fichier à livrer : chemin dans les assets de l'éditeur → chemin dans `assets` du dépôt du jeu (hors git).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Livre {
    /// Source (éditeur).
    pub de: PathBuf,
    /// Cible (jeu).
    pub vers: PathBuf,
}

/// Chemin relatif sûr (tout fichier) : segments non vides, sans `.` ni `..`, sans `\`, `:` ni caractère de contrôle,
/// 256 caractères au plus.
pub fn relatif_sur(c: &str) -> bool {
    c.len() <= mcf_carte::bibliotheque::MAX_CHEMIN
        && !c.starts_with('/')
        && !c.chars().any(|ch| ch == '\\' || ch == ':' || ch.is_control())
        && c.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
}

/// Résout l'`uri` d'un fichier externe du modèle `modele` (chemins relatifs à une même racine) : `%XX` décodé,
/// `..` permis tant que le résultat reste sous la racine. `None` : URI absolue, hors de la racine ou non sûre.
pub fn resoudre_uri(modele: &str, uri: &str) -> Option<String> {
    let octets = uri.as_bytes();
    let mut decode = Vec::with_capacity(octets.len());
    let mut i = 0;
    while i < octets.len() {
        if octets[i] == b'%' {
            let h = std::str::from_utf8(octets.get(i + 1..i + 3)?).ok()?;
            decode.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            decode.push(octets[i]);
            i += 1;
        }
    }
    let uri = String::from_utf8(decode).ok()?;
    if uri.contains("://") || uri.starts_with('/') {
        return None;
    }
    let mut segments: Vec<&str> = modele.split('/').collect();
    segments.pop();
    for s in uri.split('/') {
        match s {
            "." => {}
            ".." => {
                segments.pop()?;
            }
            _ => segments.push(s),
        }
    }
    let r = segments.join("/");
    relatif_sur(&r).then_some(r)
}

/// Ajoute à `livraison` le fichier `rel` (de `source/rel` vers `cible/rel`) et, pour un `.glb`, ses fichiers externes
/// (textures, tampons). Fichier absent, refusé ou illisible : une erreur dans `erreurs`.
pub fn livrer(
    source: &Path,
    cible: &Path,
    rel: &str,
    livraison: &mut BTreeSet<Livre>,
    erreurs: &mut Vec<String>,
) {
    if !relatif_sur(rel) {
        erreurs.push(format!("chemin refusé : {rel}"));
        return;
    }
    let de = source.join(rel);
    let meta = match std::fs::symlink_metadata(&de) {
        Ok(m) if m.is_file() && m.len() <= MAX_OCTETS_LIVRE => m,
        Ok(_) => {
            erreurs.push(format!(
                "{} : fichier ordinaire de 256 Mo au plus attendu",
                de.display()
            ));
            return;
        }
        Err(_) => {
            erreurs.push(format!("fichier absent de l'éditeur : {}", de.display()));
            return;
        }
    };
    let nouveau = livraison.insert(Livre {
        de: de.clone(),
        vers: cible.join(rel),
    });
    if !nouveau || !rel.to_ascii_lowercase().ends_with(".glb") {
        return;
    }
    let mut limites = mcf_monde::glb::LimitesGlb::default();
    limites.taille_fichier = MAX_OCTETS_LIVRE;
    let uris = std::fs::File::open(&de)
        .map_err(|e| e.to_string())
        .and_then(|mut f| mcf_monde::glb::uris_externes(&mut f, meta.len(), &limites));
    match uris {
        Ok(uris) => {
            for u in uris {
                match resoudre_uri(rel, &u) {
                    Some(r) => livrer(source, cible, &r, livraison, erreurs),
                    None => erreurs.push(format!("{} : fichier externe refusé « {u} »", de.display())),
                }
            }
        }
        Err(e) => erreurs.push(format!("{} : {e}", de.display())),
    }
}

/// Copie la `livraison` (fichiers ordinaires de 256 Mo au plus ; liens refusés). Un fichier identique déjà présent
/// n'est pas recopié ; sinon copie dans un fichier temporaire puis renommage. Renvoie (copiés, déjà à jour).
pub fn copier_livraison(livraison: &[Livre]) -> Result<(usize, usize), String> {
    let (mut copies, mut a_jour) = (0, 0);
    for Livre { de, vers } in livraison {
        let meta = std::fs::symlink_metadata(de).map_err(|e| format!("{} : {e}", de.display()))?;
        if !meta.is_file() || meta.len() > MAX_OCTETS_LIVRE {
            return Err(format!(
                "{} : fichier ordinaire de 256 Mo au plus attendu",
                de.display()
            ));
        }
        if let Ok(m) = std::fs::symlink_metadata(vers) {
            if !m.is_file() {
                return Err(format!(
                    "{} : lien ou dossier à la place d'un fichier livré",
                    vers.display()
                ));
            }
            if m.len() == meta.len()
                && std::fs::read(vers).ok()
                    == Some(std::fs::read(de).map_err(|e| format!("{} : {e}", de.display()))?)
            {
                a_jour += 1;
                continue;
            }
        }
        if let Some(parent) = vers.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{} : {e}", parent.display()))?;
        }
        let mut nom = vers.file_name().unwrap_or_default().to_os_string();
        nom.push(".copie");
        let temporaire = vers.with_file_name(nom);
        std::fs::copy(de, &temporaire).map_err(|e| format!("{} : {e}", temporaire.display()))?;
        std::fs::rename(&temporaire, vers).map_err(|e| {
            let _ = std::fs::remove_file(&temporaire);
            format!("{} : {e}", vers.display())
        })?;
        copies += 1;
    }
    Ok((copies, a_jour))
}

/// Fichier de `carte/` que `main` du jeu a changé depuis la base du disque, et que le disque n'a pas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangementJeu {
    /// Le disque a encore la version de la base : publier effacerait le changement du jeu (refus).
    Perdu(String),
    /// Le disque et le jeu ont changé le fichier chacun de leur côté (confirmation).
    DesDeuxCotes(String),
}

/// Identifiant git d'un objet (`<rev>:<chemin>`), `None` s'il n'existe pas.
fn objet_git(wt: &Path, rev: &str, chemin: &str) -> Option<String> {
    lancer(
        wt,
        "git",
        &["rev-parse", "--verify", "--quiet", &format!("{rev}:{chemin}")],
    )
    .ok()
}

/// Fichiers de `carte/` changés par `main` du jeu (`vers`) depuis `base` et différents sur le disque (`source`,
/// dossier de la carte enregistrée), classés ([`ChangementJeu`]). `exports/` et `references/` (non publiés) sont
/// ignorés. `wt` : dépôt où `base` et `vers` existent.
pub fn changements_du_jeu(
    wt: &Path,
    base: &str,
    vers: &str,
    source: &Path,
) -> Result<Vec<ChangementJeu>, String> {
    let prefixe = format!("{DOSSIER_CARTE}/");
    let liste = lancer(
        wt,
        "git",
        &[
            "diff",
            "--name-only",
            "--no-renames",
            base,
            vers,
            "--",
            DOSSIER_CARTE,
        ],
    )?;
    let mut v = Vec::new();
    for chemin in liste.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Some(rel) = chemin.strip_prefix(&prefixe) else {
            continue;
        };
        if rel.starts_with("exports/") || rel.starts_with("references/") {
            continue;
        }
        let disque = source.join(rel);
        let h_disque = if disque.is_file() {
            let d = disque.to_string_lossy().into_owned();
            Some(lancer(
                wt,
                "git",
                &["hash-object", &format!("--path={chemin}"), &d],
            )?)
        } else {
            None
        };
        if h_disque == objet_git(wt, vers, chemin) {
            continue;
        }
        v.push(if h_disque == objet_git(wt, base, chemin) {
            ChangementJeu::Perdu(chemin.to_owned())
        } else {
            ChangementJeu::DesDeuxCotes(chemin.to_owned())
        });
    }
    Ok(v)
}

/// Chemin du fichier qui garde le SHA de la dernière publication directe (dossier git commun du dépôt du jeu).
fn fichier_derniere(depot: &Path) -> Result<PathBuf, String> {
    lancer(
        depot,
        "git",
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .map(|d| PathBuf::from(d).join(FICHIER_DERNIERE))
}

/// Base du disque : dernière publication directe si elle est dans `origin/main` et après le point commun de la copie
/// de travail ; sinon le point commun (`merge-base HEAD origin/main`) de la copie de travail du jeu.
fn base_du_disque(depot: &Path) -> Result<String, String> {
    let commun = lancer(depot, "git", &["merge-base", "HEAD", "origin/main"])?;
    let derniere = fichier_derniere(depot)
        .ok()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit()));
    if let Some(d) = derniere {
        let ancetre = |a: &str, b: &str| lancer(depot, "git", &["merge-base", "--is-ancestor", a, b]).is_ok();
        if ancetre(&d, "origin/main") && ancetre(&commun, &d) {
            return Ok(d);
        }
    }
    Ok(commun)
}

/// Résultat de la préparation (worktree prêt, carte copiée, validée et comparée).
#[derive(Debug, Clone, Default)]
pub struct Rapport {
    /// Worktree de publication.
    pub worktree: PathBuf,
    /// Commit de `origin/main` sur lequel la validation a été faite.
    pub base: String,
    /// Erreurs de validation : non vide = publication refusée.
    pub erreurs: Vec<String>,
    /// Écarts avec la carte publiée.
    pub ecarts: Vec<Ecart>,
    /// La carte publiée n'a pas pu être lue (les écarts comptent alors tout comme ajouté).
    pub ancienne_illisible: Option<String>,
    /// Empreinte de la carte copiée (SHA-256 hexadécimal), fichiers et octets hachés.
    pub empreinte: Option<(String, u64, u64)>,
    /// Plantes de la végétation : ajoutées au catalogue du jeu (dans le worktree), modèles utilisés.
    pub plantes: PlantesPubliees,
    /// Modèles de décor ajoutés au catalogue du jeu (dans le worktree), pris dans le catalogue de l'éditeur.
    pub decor_ajoute: Vec<String>,
    /// Fichiers que la carte utilise (plantes et leurs LOD, modèles des fiches de bâtiments et du décor avec leurs
    /// fichiers externes, textures des blocs), copiés hors git dans `assets` du jeu au moment de publier.
    pub livraison: Vec<Livre>,
    /// Fichiers de `carte/` changés des deux côtés (disque et `main` du jeu) : la publication attend une
    /// confirmation.
    pub des_deux_cotes: Vec<String>,
    /// Copie de travail du dépôt du jeu (pour noter la dernière publication directe).
    pub depot: PathBuf,
}

impl Rapport {
    /// Nombre total d'objets retirés.
    pub fn retires(&self) -> usize {
        self.ecarts.iter().map(|e| e.retires.len()).sum()
    }

    /// Résumé en une ligne par genre.
    pub fn resume(&self) -> String {
        self.ecarts
            .iter()
            .map(|e| format!("{} : +{} / −{}", e.genre, e.ajoutes, e.retires.len()))
            .collect::<Vec<_>>()
            .join(" ; ")
    }

    /// Corps de la PR du jeu (Markdown).
    pub fn corps_pr(&self) -> String {
        let mut t = String::from("Carte publiée depuis l'éditeur MCF Engine (« Publier sur le jeu »).\n\n");
        t.push_str("## Validation\n");
        t.push_str("Même contrôle que le jeu : `Monde::ouvrir` (via `Carte::ouvrir_pour_jeu`), racine des ");
        t.push_str(
            "collisions `assets/batiments_col` et catalogue `assets/bibliotheque.json` de `origin/main`. ",
        );
        t.push_str("Résultat : OK.\n\n");
        if !self.plantes.fichiers.is_empty() {
            t.push_str(&format!(
                "Plantes de la végétation : {} modèle(s), {} ajouté(s) au catalogue (famille `{}`) ; \
                 fichiers sous `assets/{DOSSIER_PLANTES}/`.\n",
                self.plantes.fichiers.len(),
                self.plantes.ajoutees.len(),
                FAMILLE_PUBLIEE.0,
            ));
            for a in &self.plantes.ajoutees {
                t.push_str(&format!("- {a}\n"));
            }
            t.push('\n');
        }
        if !self.decor_ajoute.is_empty() {
            t.push_str(&format!(
                "Décor : {} modèle(s) ajouté(s) au catalogue (famille `{}`), pris dans le catalogue de l'éditeur :\n",
                self.decor_ajoute.len(),
                FAMILLE_DECOR_PUBLIEE.0,
            ));
            for a in &self.decor_ajoute {
                t.push_str(&format!("- {a}\n"));
            }
            t.push('\n');
        }
        if !self.livraison.is_empty() {
            t.push_str(&format!(
                "Fichiers livrés hors dépôt dans `assets/` (plantes, modèles des bâtiments et du décor, \
                 textures des blocs) : {}.\n\n",
                self.livraison.len()
            ));
        }
        if !self.des_deux_cotes.is_empty() {
            t.push_str("Fichiers de la carte changés aussi sur main du jeu (publiés après confirmation) :\n");
            for f in &self.des_deux_cotes {
                t.push_str(&format!("- {f}\n"));
            }
            t.push('\n');
        }
        if let Some((hex, fichiers, octets)) = &self.empreinte {
            t.push_str(&format!(
                "Empreinte de la carte : `{hex}` ({fichiers} fichiers, {octets} octets).\n\n"
            ));
        }
        t.push_str("## Écarts avec la carte publiée\n");
        if let Some(e) = &self.ancienne_illisible {
            t.push_str(&format!(
                "Carte publiée illisible ({e}) : tous les objets comptent comme ajoutés.\n\n"
            ));
        }
        for e in &self.ecarts {
            t.push_str(&format!(
                "- {} : {} ajouté(s), {} retiré(s)\n",
                e.genre,
                e.ajoutes,
                e.retires.len()
            ));
        }
        let retires: Vec<&String> = self.ecarts.iter().flat_map(|e| &e.retires).collect();
        if !retires.is_empty() {
            t.push_str("\n### Retirés\n");
            for r in retires.iter().take(RETRAITS_LISTES_MAX) {
                t.push_str(&format!("- {r}\n"));
            }
            if retires.len() > RETRAITS_LISTES_MAX {
                t.push_str(&format!(
                    "- … et {} autre(s)\n",
                    retires.len() - RETRAITS_LISTES_MAX
                ));
            }
        }
        t
    }
}

/// Commande sans fenêtre de console (Windows).
fn commande(programme: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(programme);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Lance `programme args` dans `dossier` ; renvoie la sortie standard, ou une erreur avec la sortie d'erreur.
fn lancer(dossier: &Path, programme: &str, args: &[&str]) -> Result<String, String> {
    let sortie = commande(programme)
        .args(args)
        .current_dir(dossier)
        .output()
        .map_err(|e| format!("{programme} introuvable ou refusé : {e}"))?;
    if sortie.status.success() {
        Ok(String::from_utf8_lossy(&sortie.stdout).trim().to_owned())
    } else {
        Err(format!(
            "{programme} {} : {}",
            args.join(" "),
            String::from_utf8_lossy(&sortie.stderr).trim()
        ))
    }
}

/// Worktree de publication à jour sur `origin/main` (créé s'il manque). Refuse un dossier qui n'est pas un worktree
/// du même dépôt.
fn preparer_worktree(depot: &Path) -> Result<PathBuf, String> {
    lancer(depot, "git", &["fetch", "origin", "main"])?;
    let wt = dossier_worktree(depot);
    if wt.exists() {
        let commun = |d: &Path| {
            lancer(
                d,
                "git",
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )
            .map(|s| PathBuf::from(s.replace('\\', "/")))
        };
        if !wt.join(".git").is_file() || commun(&wt)? != commun(depot)? {
            return Err(format!(
                "{} existe mais n'est pas un worktree du dépôt du jeu : le déplacer, puis recommencer.",
                wt.display()
            ));
        }
        lancer(&wt, "git", &["checkout", "--force", "--detach", "origin/main"])?;
        lancer(&wt, "git", &["clean", "-fd", "--", DOSSIER_CARTE])?;
    } else {
        // Une entrée de worktree dont le dossier a disparu bloquerait `worktree add`.
        lancer(depot, "git", &["worktree", "prune"])?;
        let chemin = wt.to_string_lossy().into_owned();
        lancer(
            depot,
            "git",
            &["worktree", "add", "--detach", &chemin, "origin/main"],
        )?;
    }
    Ok(wt)
}

/// Étapes 2 à 5 (fil de fond).
fn preparer(source: &Path, depot: &Path, etape: &dyn Fn(&str)) -> Result<Rapport, String> {
    etape("Préparation du worktree de publication (origin/main du jeu)…");
    let wt = preparer_worktree(depot)?;
    let cible = wt.join(DOSSIER_CARTE);
    if source.starts_with(&wt) {
        return Err(
            "La carte ouverte est dans le worktree de publication : ouvrir la carte de travail.".into(),
        );
    }
    let mut rapport = Rapport {
        worktree: wt.clone(),
        base: lancer(&wt, "git", &["rev-parse", "HEAD"])?,
        depot: depot.to_path_buf(),
        ..Default::default()
    };
    etape("Changements de la carte sur main du jeu…");
    let base_disque = base_du_disque(depot)?;
    for c in changements_du_jeu(&wt, &base_disque, "HEAD", source)? {
        match c {
            ChangementJeu::Perdu(f) => rapport.erreurs.push(format!(
                "{f} : changé sur main du jeu, pas sur le disque (publier l'effacerait). Mettre la copie de travail \
                 du jeu à jour (git pull), rouvrir la carte, puis recommencer."
            )),
            ChangementJeu::DesDeuxCotes(f) => rapport.des_deux_cotes.push(f),
        }
    }
    etape("Lecture de la carte publiée…");
    let ancienne = match Carte::ouvrir_pour_jeu(&cible) {
        Ok(c) => Inventaire::depuis(&c),
        Err(e) => {
            rapport.ancienne_illisible = Some(e);
            Inventaire::default()
        }
    };
    etape("Copie de la carte enregistrée…");
    copier_carte(source, &cible)?;
    etape("Validation comme le jeu (carte, collisions, catalogue)…");
    let assets = wt.join("assets");
    let racine = assets.join(DOSSIER_COLLISIONS);
    if let Err(e) = verifier_racine_collisions(&racine) {
        rapport.erreurs.push(e);
    }
    let mut options = mcf_monde::Options::default();
    options.racine_modeles = Some(racine);
    let monde = match mcf_monde::Monde::ouvrir(&cible, &options) {
        Ok(monde) => {
            rapport.empreinte = monde.empreinte_contenu().map(|e| (e.hex(), e.fichiers, e.octets));
            Some(monde)
        }
        Err(e) => {
            rapport.erreurs.push(format!("carte refusée par le jeu : {e}"));
            None
        }
    };
    let nouvelle = match Carte::ouvrir_pour_jeu(&cible) {
        Ok(c) => {
            if let Some(e) = refus_fondations(&c, JEU_LIT_FONDATIONS) {
                rapport.erreurs.push(e);
            }
            etape("Plantes de la végétation (catalogue du jeu)…");
            let mut livraison = BTreeSet::new();
            if let Err(mut e) = preparer_plantes(&c, &assets, depot, &mut rapport, &mut livraison) {
                rapport.erreurs.append(&mut e);
            }
            etape("Décor (catalogue du jeu)…");
            match preparer_decor(&c, &assets) {
                Ok(ajoutes) => rapport.decor_ajoute = ajoutes,
                Err(mut e) => rapport.erreurs.append(&mut e),
            }
            etape("Fichiers utilisés par la carte (bâtiments, décor, textures)…");
            preparer_livraison(
                &c,
                monde.as_ref(),
                &assets,
                depot,
                &mut livraison,
                &mut rapport.erreurs,
            );
            rapport.livraison = livraison.into_iter().collect();
            Inventaire::depuis(&c)
        }
        Err(e) => {
            // Déjà signalé par `Monde::ouvrir`.
            if rapport.erreurs.is_empty() {
                rapport.erreurs.push(format!("carte illisible : {e}"));
            }
            return Ok(rapport);
        }
    };
    match lire_catalogue_jeu(&assets) {
        Ok(catalogue) => {
            for m in modeles_absents(&nouvelle, &catalogue) {
                rapport
                    .erreurs
                    .push(format!("modèle de décor « {m} » absent du catalogue du jeu"));
            }
        }
        Err(e) => rapport.erreurs.push(format!("catalogue du jeu illisible : {e}")),
    }
    rapport.ecarts = ecarts(&ancienne, &nouvelle);
    Ok(rapport)
}

/// Modèles de décor de `carte` absents du catalogue du jeu : ajoutés depuis le catalogue de l'éditeur
/// ([`completer_catalogue_decor`]) dans `<assets>/bibliotheque.json` du worktree (écrit seulement si un modèle
/// manque). Leurs fichiers sont livrés ensuite par [`preparer_livraison`]. Rend les identifiants ajoutés.
fn preparer_decor(carte: &Carte, assets: &Path) -> Result<Vec<String>, Vec<String>> {
    let modeles: BTreeSet<String> = carte.decor.values().map(|o| o.modele.clone()).collect();
    if modeles.is_empty() {
        return Ok(Vec::new());
    }
    let chemin = assets.join("bibliotheque.json");
    let texte = std::fs::read_to_string(&chemin).map_err(|e| vec![format!("{} : {e}", chemin.display())])?;
    let mut jeu = mcf_carte::bibliotheque::Bibliotheque::depuis_json(&texte)
        .map_err(|e| vec![format!("catalogue du jeu : {e}")])?;
    // Rien à ajouter : l'éditeur n'est pas lu.
    if modeles.iter().all(|m| jeu.chercher_id(m).is_some()) {
        return Ok(Vec::new());
    }
    let editeur = super::bibliotheque::charger(&super::bibliotheque::racine_assets());
    let Some(editeur) = editeur.biblio else {
        return Err(vec![format!(
            "bibliothèque de l'éditeur illisible : {}",
            editeur.erreur.unwrap_or_default()
        )]);
    };
    let decor = completer_catalogue_decor(&mut jeu, &editeur, &modeles)?;
    if !decor.ajoutees.is_empty() {
        std::fs::write(&chemin, jeu.vers_json()).map_err(|e| vec![format!("{} : {e}", chemin.display())])?;
    }
    Ok(decor.ajoutees)
}

/// Plantes de la végétation de `carte` : complète `<assets>/bibliotheque.json` du worktree (écrit seulement si une
/// plante manque), vérifie les modèles dans la bibliothèque de l'éditeur et note les fichiers à copier vers
/// `<depot>/assets` au moment de publier.
fn preparer_plantes(
    carte: &Carte,
    assets: &Path,
    depot: &Path,
    rapport: &mut Rapport,
    livraison: &mut BTreeSet<Livre>,
) -> Result<(), Vec<String>> {
    let modeles = modeles_plantes(&carte.vegetation);
    if modeles.is_empty() {
        return Ok(());
    }
    let editeur = super::bibliotheque::charger(&super::bibliotheque::racine_assets());
    let Some(editeur) = editeur.biblio else {
        return Err(vec![format!(
            "bibliothèque de l'éditeur illisible : {}",
            editeur.erreur.unwrap_or_default()
        )]);
    };
    let chemin = assets.join("bibliotheque.json");
    let texte = std::fs::read_to_string(&chemin).map_err(|e| vec![format!("{} : {e}", chemin.display())])?;
    let mut jeu = mcf_carte::bibliotheque::Bibliotheque::depuis_json(&texte)
        .map_err(|e| vec![format!("catalogue du jeu : {e}")])?;
    let plantes = completer_catalogue(&mut jeu, &editeur, &modeles)?;
    if !plantes.ajoutees.is_empty() {
        std::fs::write(&chemin, jeu.vers_json()).map_err(|e| vec![format!("{} : {e}", chemin.display())])?;
    }
    let source = super::bibliotheque::racine_assets().join(super::bibliotheque::DOSSIER);
    let cible = depot.join("assets");
    let mut erreurs = Vec::new();
    for f in &plantes.fichiers {
        for rel in fichiers_plante(&source, f) {
            livrer(&source, &cible, &rel, livraison, &mut erreurs);
        }
    }
    rapport.plantes = plantes;
    if erreurs.is_empty() { Ok(()) } else { Err(erreurs) }
}

/// Fichiers des bâtiments et du décor de `carte`, et textures des blocs : de l'éditeur vers `<depot>/assets`.
/// Modèle des bâtiments : `fichier` de la fiche du jeu (`monde`, racine des collisions du worktree), sous
/// [`DOSSIER_BATIMENTS`]. Décor : `fichier` du catalogue du jeu (`<assets>/bibliotheque.json` du worktree), sous
/// le dossier de la bibliothèque. Un fichier manquant dans l'éditeur ajoute une erreur : pas de publication
/// partielle.
fn preparer_livraison(
    carte: &Carte,
    monde: Option<&mcf_monde::Monde>,
    assets: &Path,
    depot: &Path,
    livraison: &mut BTreeSet<Livre>,
    erreurs: &mut Vec<String>,
) {
    let editeur = super::bibliotheque::racine_assets();
    let cible = depot.join("assets");
    let fiches: BTreeSet<&str> = carte
        .batiments
        .values()
        .filter_map(|b| b.modele.as_ref().map(|m| m.fiche.as_str()))
        .collect();
    if let Some(monde) = monde {
        for id in &fiches {
            match monde.fiche(id) {
                Some(f) => livrer(
                    &editeur.join(DOSSIER_BATIMENTS),
                    &cible.join(DOSSIER_BATIMENTS),
                    &f.fichier,
                    livraison,
                    erreurs,
                ),
                None => erreurs.push(format!("fiche de bâtiment « {id} » absente du catalogue du jeu")),
            }
        }
    }
    let modeles: BTreeSet<&str> = carte.decor.values().map(|o| o.modele.as_str()).collect();
    if !modeles.is_empty() {
        let chemin = assets.join("bibliotheque.json");
        match std::fs::read_to_string(&chemin)
            .map_err(|e| e.to_string())
            .and_then(|t| mcf_carte::bibliotheque::Bibliotheque::depuis_json(&t))
        {
            Ok(jeu) => {
                let biblio = super::bibliotheque::DOSSIER;
                for m in modeles {
                    // Modèle absent du catalogue du jeu : déjà refusé par `modeles_absents`.
                    if let Some(o) = jeu.chercher_id(m) {
                        livrer(
                            &editeur.join(biblio),
                            &cible.join(biblio),
                            &o.fichier,
                            livraison,
                            erreurs,
                        );
                    }
                }
            }
            Err(e) => erreurs.push(format!("{} : {e}", chemin.display())),
        }
    }
    if !carte.batiments.is_empty() {
        for role in ROLES_BATI {
            for c in CARTES_BATI {
                livrer(
                    &editeur.join(TEXTURES_EDITEUR),
                    &cible.join(TEXTURES_JEU),
                    &format!("{role}/{c}.png"),
                    livraison,
                    erreurs,
                );
            }
        }
    }
}

/// Fin de la publication.
#[derive(Debug, Clone)]
pub enum Issue {
    /// Commit poussé sur `main` du jeu (SHA).
    Direct(String),
    /// PR ouverte (lien), voie [`VARIABLE_PR`].
    Pr(String),
    /// La carte est identique à la version publiée.
    RienAPublier,
}

/// Voie de publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voie {
    /// Commit direct sur `main` du jeu (par défaut).
    Direct,
    /// Branche + PR (`gh`), seulement avec [`VARIABLE_PR`]`=1`.
    Pr,
}

/// Voie choisie selon la valeur de [`VARIABLE_PR`].
pub fn voie(variable: Option<&str>) -> Voie {
    match variable.map(str::trim) {
        Some("1") => Voie::Pr,
        _ => Voie::Direct,
    }
}

/// Message de fin d'une publication directe.
pub fn message_direct(sha: &str) -> String {
    format!("Carte poussée sur main du jeu : {sha}. {NOTE_SERVEUR}.")
}

/// Refus si `main` a changé un des [`CHEMINS_VALIDES`] depuis la base validée (`fichiers` : sortie de
/// `git diff --name-only`).
pub fn refus_main_change(fichiers: &str) -> Option<String> {
    let liste: Vec<&str> = fichiers
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if liste.is_empty() {
        return None;
    }
    let mut t = format!(
        "main du jeu a changé {} fichier(s) de la carte ou de la validation depuis la validation ({}",
        liste.len(),
        liste.iter().take(5).copied().collect::<Vec<_>>().join(", ")
    );
    if liste.len() > 5 {
        t.push_str(", …");
    }
    t.push_str(") : rien n'est forcé. Mettre la carte de travail à jour, puis publier de nouveau.");
    Some(t)
}

/// Voie directe : commit (message dans le fichier `message`) sur la base validée, puis push sur `main`. Si `main` a
/// bougé : `fetch`, refus si un des [`CHEMINS_VALIDES`] a changé depuis `base`, sinon `rebase` et nouvel envoi.
/// Renvoie le SHA poussé.
pub fn pousser_direct(wt: &Path, base: &str, message: &Path, etape: &dyn Fn(&str)) -> Result<String, String> {
    let chemin_message = message.to_string_lossy().into_owned();
    lancer(wt, "git", &["commit", "-F", &chemin_message])?;
    let mut tentative = 0;
    loop {
        tentative += 1;
        etape("Envoi direct sur main du jeu (git push)…");
        let erreur = match lancer(wt, "git", &["push", "origin", "HEAD:refs/heads/main"]) {
            Ok(_) => return lancer(wt, "git", &["rev-parse", "HEAD"]),
            Err(e) => e,
        };
        lancer(wt, "git", &["fetch", "origin", "main"])?;
        // `main` n'a pas bougé : l'envoi a échoué pour une autre raison (droits, réseau).
        if lancer(wt, "git", &["merge-base", "--is-ancestor", "origin/main", "HEAD"]).is_ok() {
            return Err(erreur);
        }
        if tentative >= ENVOIS_MAX {
            return Err(format!(
                "main du jeu bouge sans arrêt ({tentative} envois refusés) : {erreur}"
            ));
        }
        let mut args = vec!["diff", "--name-only", base, "origin/main", "--"];
        args.extend(CHEMINS_VALIDES);
        if let Some(refus) = refus_main_change(&lancer(wt, "git", &args)?) {
            return Err(refus);
        }
        etape("main du jeu a bougé hors de la carte : rebase…");
        if let Err(e) = lancer(wt, "git", &["rebase", "origin/main"]) {
            let _ = lancer(wt, "git", &["rebase", "--abort"]);
            return Err(format!(
                "conflit au rebase sur main du jeu, rien n'est forcé : {e}"
            ));
        }
    }
}

/// Étape 6 (fil de fond) : commit et push direct sur `main` (ou branche + PR avec [`VARIABLE_PR`]`=1`).
fn publier(rapport: &Rapport, etape: &dyn Fn(&str)) -> Result<Issue, String> {
    let wt = &rapport.worktree;
    if !rapport.livraison.is_empty() {
        etape("Copie des fichiers de la carte (plantes, modèles, textures) dans assets du jeu, hors git…");
        let (copies, a_jour) = copier_livraison(&rapport.livraison)?;
        etape(&format!(
            "Fichiers livrés : {copies} copié(s), {a_jour} déjà à jour."
        ));
    }
    lancer(
        wt,
        "git",
        &["add", "-A", "--", DOSSIER_CARTE, "assets/bibliotheque.json"],
    )?;
    if lancer(wt, "git", &["diff", "--cached", "--quiet"]).is_ok() {
        return Ok(Issue::RienAPublier);
    }
    let secondes = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let quand = horodatage(secondes);
    let titre = format!("Carte : publication {quand} (UTC) — {}", rapport.resume());
    let message = std::env::temp_dir().join(format!("mcf-publication-{quand}.txt"));
    std::fs::write(&message, format!("{titre}\n\n{}", rapport.corps_pr()))
        .map_err(|e| format!("{} : {e}", message.display()))?;
    if voie(std::env::var(VARIABLE_PR).ok().as_deref()) == Voie::Direct {
        etape("Commit sur main du jeu…");
        let r = pousser_direct(wt, &rapport.base, &message, etape);
        let _ = std::fs::remove_file(&message);
        // Base du prochain contrôle des changements du jeu ([`base_du_disque`]) ; un échec ici ne défait pas
        // l'envoi.
        if let (Ok(sha), Ok(f)) = (&r, fichier_derniere(&rapport.depot)) {
            let _ = std::fs::write(f, format!("{sha}\n"));
        }
        return r.map(Issue::Direct);
    }
    let branche = format!("carte/publication-{quand}");
    etape(&format!("Commit sur {branche}…"));
    let r = lancer(wt, "git", &["switch", "-c", &branche])
        .and_then(|_| envoyer(wt, &branche, &titre, &message, rapport, etape));
    let _ = std::fs::remove_file(&message);
    let sortie = r?;
    let lien = sortie
        .lines()
        .rev()
        .find(|l| l.starts_with("https://"))
        .unwrap_or(&sortie)
        .to_owned();
    Ok(Issue::Pr(lien))
}

/// Commit (message dans le fichier `message`), push, puis PR (le même fichier reçoit le corps de la PR).
/// Renvoie la sortie de `gh pr create`.
fn envoyer(
    wt: &Path,
    branche: &str,
    titre: &str,
    message: &Path,
    rapport: &Rapport,
    etape: &dyn Fn(&str),
) -> Result<String, String> {
    let chemin_message = message.to_string_lossy().into_owned();
    lancer(wt, "git", &["commit", "-F", &chemin_message])?;
    etape("Envoi (git push)…");
    lancer(wt, "git", &["push", "-u", "origin", branche])?;
    etape("Ouverture de la PR (gh)…");
    std::fs::write(message, rapport.corps_pr()).map_err(|e| format!("{} : {e}", message.display()))?;
    lancer(
        wt,
        "gh",
        &[
            "pr",
            "create",
            "--repo",
            DEPOT_GITHUB_JEU,
            "--base",
            "main",
            "--head",
            branche,
            "--title",
            titre,
            "--body-file",
            &chemin_message,
        ],
    )
}

/// Message du fil de fond vers l'interface.
enum Message {
    /// Étape en cours (texte affiché).
    Etape(String),
    /// Fin de la préparation (étapes 2 à 5).
    Prepare(Result<Box<Rapport>, String>),
    /// Fin de la publication (étape 6).
    Publie(Result<Issue, String>),
}

/// État affiché.
#[derive(Debug, Clone, Default)]
enum Etat {
    /// Rien en cours.
    #[default]
    Repos,
    /// Fil de fond en cours.
    EnCours,
    /// Trop d'objets retirés : la liste attend une confirmation.
    Confirmation(Box<Rapport>),
    /// Validation refusée : erreurs.
    Refusee(Vec<String>),
    /// Publication finie : issue et dernière étape.
    Faite(Issue, String),
    /// Arrêt sur une erreur (git, gh, disque).
    Echec(String),
}

/// État de la publication (dans [`Edition`]).
#[derive(Default)]
pub struct Publication {
    /// Dossier du dépôt du jeu (saisi ou détecté).
    pub depot: String,
    etat: Etat,
    etape: String,
    recepteur: Option<Mutex<mpsc::Receiver<Message>>>,
}

impl Publication {
    fn lancer_fil(&mut self, travail: impl FnOnce(&mpsc::Sender<Message>) + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.recepteur = Some(Mutex::new(rx));
        self.etat = Etat::EnCours;
        std::thread::spawn(move || travail(&tx));
    }

    fn demarrer(&mut self, source: PathBuf, depot: PathBuf) {
        self.etape = "Démarrage…".into();
        self.lancer_fil(move |tx| {
            let etape = |s: &str| {
                let _ = tx.send(Message::Etape(s.to_owned()));
            };
            let _ = tx.send(Message::Prepare(preparer(&source, &depot, &etape).map(Box::new)));
        });
    }

    fn continuer(&mut self, rapport: Rapport) {
        self.lancer_fil(move |tx| {
            let etape = |s: &str| {
                let _ = tx.send(Message::Etape(s.to_owned()));
            };
            let _ = tx.send(Message::Publie(publier(&rapport, &etape)));
        });
    }

    /// Relève les messages du fil de fond.
    fn relever(&mut self, projet: &mut Projet) {
        let messages: Vec<Message> = match &self.recepteur {
            Some(rx) => rx.lock().map(|rx| rx.try_iter().collect()).unwrap_or_default(),
            None => return,
        };
        for m in messages {
            match m {
                Message::Etape(s) => self.etape = s,
                Message::Prepare(Err(e)) | Message::Publie(Err(e)) => {
                    projet.echec(format!("Publication arrêtée : {e}"));
                    self.etat = Etat::Echec(e);
                }
                Message::Prepare(Ok(r)) if !r.erreurs.is_empty() => {
                    projet.echec(format!("Publication refusée : {} erreur(s).", r.erreurs.len()));
                    self.etat = Etat::Refusee(r.erreurs);
                }
                Message::Prepare(Ok(r)) if r.retires() > SEUIL_RETRAITS || !r.des_deux_cotes.is_empty() => {
                    projet.attention(format!(
                        "{} objets retirés, {} fichier(s) changés aussi sur main du jeu : confirmation demandée.",
                        r.retires(),
                        r.des_deux_cotes.len()
                    ));
                    self.etat = Etat::Confirmation(r);
                }
                Message::Prepare(Ok(r)) => {
                    let resume = r.resume();
                    self.continuer(*r);
                    self.etape = format!("Validation OK ({resume}).");
                }
                Message::Publie(Ok(issue)) => {
                    match &issue {
                        Issue::Direct(sha) => projet.succes("Carte publiée", message_direct(sha)),
                        Issue::Pr(lien) => {
                            projet.succes("Carte publiée", format!("PR du jeu ouverte : {lien}"))
                        }
                        Issue::RienAPublier => {
                            projet.info("Rien à publier : la carte est identique à la version publiée.")
                        }
                    }
                    self.etat = Etat::Faite(issue, self.etape.clone());
                }
            }
        }
    }
}

/// Section « Publier sur le jeu » de l'étape Exporter.
pub fn panneau(ui: &mut egui::Ui, projet: &mut Projet, edition: &mut Edition) {
    let p = &mut edition.publication;
    p.relever(projet);
    if p.depot.is_empty()
        && let Some(d) = trouver_depot(
            projet.carte.dossier.as_deref(),
            std::env::var(VARIABLE_DEPOT).ok(),
        )
    {
        p.depot = d.to_string_lossy().into_owned();
    }
    ui.horizontal(|ui| {
        ui.label("Dépôt du jeu :");
        ui.text_edit_singleline(&mut p.depot);
    });
    let occupe = matches!(p.etat, Etat::EnCours | Etat::Confirmation(_));
    let bouton = ui
        .add_enabled(!occupe, egui::Button::new("Publier sur le jeu"))
        .on_hover_text(
            "Enregistre, valide comme le jeu, puis pousse la carte sur main du dépôt du jeu \
             (PR seulement avec MCF_PUBLICATION_PR=1).",
        );
    if bouton.clicked() {
        let depot = PathBuf::from(p.depot.trim());
        if p.depot.trim().is_empty() || !depot.join(".git").exists() {
            projet.echec("Indiquez le dossier du dépôt du jeu (il contient .git).");
        } else {
            super::outils::enregistrer(projet, edition);
            let p = &mut edition.publication;
            match (&projet.carte.dossier, projet.erreur) {
                (Some(source), false) => p.demarrer(source.clone(), depot),
                (None, _) => projet.echec("Enregistrez d'abord la carte dans un dossier."),
                (_, true) => {} // L'échec de l'enregistrement est déjà affiché.
            }
        }
    }
    let p = &mut edition.publication;
    match p.etat.clone() {
        Etat::Repos => {}
        Etat::EnCours => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(p.etape.as_str());
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        Etat::Refusee(erreurs) => {
            ui.colored_label(
                egui::Color32::LIGHT_RED,
                "Publication refusée : la carte ne passe pas la validation du jeu.",
            );
            egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                for e in &erreurs {
                    ui.label(format!("• {e}"));
                }
            });
        }
        Etat::Echec(e) => {
            ui.colored_label(egui::Color32::LIGHT_RED, format!("Publication arrêtée : {e}"));
        }
        Etat::Faite(Issue::Direct(sha), etape) => {
            ui.label(etape);
            ui.label(message_direct(&sha));
        }
        Etat::Faite(Issue::Pr(lien), etape) => {
            ui.label(etape);
            ui.hyperlink_to(format!("PR du jeu : {lien}"), lien);
        }
        Etat::Faite(Issue::RienAPublier, _) => {
            ui.label("Rien à publier : la carte est identique à la version publiée.");
        }
        Etat::Confirmation(rapport) => {
            let mut decision = None;
            egui::Window::new("Confirmer la publication")
                .collapsible(false)
                .resizable(true)
                .show(ui.ctx(), |ui| {
                    ui.label(format!(
                        "{} objets seront retirés de la carte du jeu (confirmation au-delà de {SEUIL_RETRAITS}).",
                        rapport.retires()
                    ));
                    ui.label(rapport.resume());
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for r in rapport.ecarts.iter().flat_map(|e| &e.retires) {
                            ui.label(r);
                        }
                    });
                    if !rapport.des_deux_cotes.is_empty() {
                        ui.separator();
                        ui.label(format!(
                            "{} fichier(s) de la carte ont changé aussi sur main du jeu : la version du disque les \
                             remplacera.",
                            rapport.des_deux_cotes.len()
                        ));
                        egui::ScrollArea::vertical()
                            .id_salt("des_deux_cotes")
                            .max_height(160.0)
                            .show(ui, |ui| {
                                for f in &rapport.des_deux_cotes {
                                    ui.label(f);
                                }
                            });
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Publier quand même").clicked() {
                            decision = Some(true);
                        }
                        if ui.button("Annuler").clicked() {
                            decision = Some(false);
                        }
                    });
                });
            match decision {
                Some(true) => p.continuer(*rapport),
                Some(false) => {
                    p.etat = Etat::Repos;
                    projet.info("Publication annulée.");
                }
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dossier_temp(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcf-publication-test-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("fichier de test");
        d
    }

    /// Catalogue d'essai : une section `nature` avec les objets (identifiant, fichier) donnés.
    fn catalogue(objets: &[(&str, &str)]) -> mcf_carte::bibliotheque::Bibliotheque {
        let objets: Vec<String> = objets
            .iter()
            .map(|(id, f)| format!(r#"{{"id":"{id}","nom":"{id}","fichier":"{f}","mots":["nature"]}}"#))
            .collect();
        mcf_carte::bibliotheque::Bibliotheque::depuis_json(&format!(
            r#"{{"format":"mcfbibliotheque","version":1,"sections":[{{"id":"nature","nom":"Nature","icone":"",
            "familles":[{{"id":"rtl_arbres","nom":"Arbres","objets":[{}]}}]}}]}}"#,
            objets.join(",")
        ))
        .expect("catalogue d'essai")
    }

    fn ids(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    /// C-2026-12-18-E5 : un modèle de décor de la carte absent du catalogue du jeu (la croix d'hôpital
    /// `hospital_cross` d'Aroun) est pris dans le catalogue de l'éditeur ; la validation reste entière.
    #[test]
    fn decor_ajoute_au_catalogue_du_jeu() {
        let croix = "props/04_Terrasses_Commerces_Habitation/ShopSigns/HospitalCross.glb";
        let banc = "props/03_Mobilier_Urbain/Banc.glb";
        let editeur = catalogue(&[("hospital_cross", croix), ("banc", banc)]);
        let mut jeu = catalogue(&[("banc", banc)]);
        let avant = jeu.clone();
        // Déjà présent : rien à ajouter.
        let d = completer_catalogue_decor(&mut jeu, &editeur, &ids(&["banc"])).expect("décor");
        assert!(d.ajoutees.is_empty());
        assert_eq!(jeu, avant);
        // Absent du jeu : ajouté dans la famille du décor publié, hors du dossier des plantes.
        let d =
            completer_catalogue_decor(&mut jeu, &editeur, &ids(&["banc", "hospital_cross"])).expect("décor");
        assert_eq!(d.ajoutees, vec!["hospital_cross".to_owned()]);
        assert_eq!(jeu.chercher_id("hospital_cross").expect("ajouté").fichier, croix);
        let section = jeu
            .sections
            .iter()
            .find(|s| s.id == SECTION_DECOR.0)
            .expect("section");
        assert!(
            section
                .familles
                .iter()
                .any(|f| f.id == FAMILLE_DECOR_PUBLIEE.0 && f.objets.len() == 1)
        );
        // Refus gardés : modèle inconnu de l'éditeur, même identifiant avec un autre fichier dans le jeu ; le
        // catalogue du jeu ne change pas.
        let mut jeu = catalogue(&[("banc", "props/autre/Banc.glb")]);
        let avant = jeu.clone();
        let e = completer_catalogue_decor(&mut jeu, &editeur, &ids(&["banc", "inconnu"])).expect_err("refus");
        assert!(
            e.iter()
                .any(|m| m.contains("inconnu") && m.contains("absent de la bibliothèque")),
            "{e:?}"
        );
        assert!(
            e.iter()
                .any(|m| m.contains("banc") && m.contains("autre fichier")),
            "{e:?}"
        );
        assert_eq!(jeu, avant);
    }

    #[test]
    fn plantes_ajoutees_au_catalogue_du_jeu() {
        let chene = "props/07_Campagne_Nature/Trees/RTL/rtl_chene.glb";
        let herbe = "props/07_Campagne_Nature/GroundCover/rtl_herbe.glb";
        let editeur = catalogue(&[("rtl_chene", chene), ("rtl_herbe", herbe)]);
        // Déjà présente avec le même fichier : rien à ajouter, catalogue inchangé.
        let mut jeu = catalogue(&[("rtl_chene", chene)]);
        let avant = jeu.clone();
        let p = completer_catalogue(&mut jeu, &editeur, &ids(&["rtl_chene"])).expect("plantes");
        assert!(p.ajoutees.is_empty());
        assert_eq!(p.fichiers, vec![chene.to_owned()]);
        assert_eq!(jeu, avant);
        // Absente du jeu : ajoutée dans la famille publiée de la section nature.
        let p = completer_catalogue(&mut jeu, &editeur, &ids(&["rtl_chene", "rtl_herbe"])).expect("plantes");
        assert_eq!(p.ajoutees, vec!["rtl_herbe".to_owned()]);
        let o = jeu.chercher_id("rtl_herbe").expect("ajoutée");
        assert_eq!(o.fichier, herbe);
        let nature = jeu.sections.iter().find(|s| s.id == "nature").expect("section");
        assert!(
            nature
                .familles
                .iter()
                .any(|f| f.id == FAMILLE_PUBLIEE.0 && f.objets.len() == 1)
        );
        // Relu tel qu'écrit.
        let relu = mcf_carte::bibliotheque::Bibliotheque::depuis_json(&jeu.vers_json()).expect("relu");
        assert_eq!(relu, jeu);
        // Seconde fois : plus rien à ajouter.
        let p = completer_catalogue(&mut jeu, &editeur, &ids(&["rtl_herbe"])).expect("plantes");
        assert!(p.ajoutees.is_empty());
    }

    #[test]
    fn plantes_refusees() {
        let chene = "props/07_Campagne_Nature/Trees/RTL/rtl_chene.glb";
        let editeur = catalogue(&[
            ("rtl_chene", chene),
            ("rtl_ailleurs", "vehicules/rtl_ailleurs.glb"),
        ]);
        let mut jeu = catalogue(&[("rtl_chene", "props/07_Campagne_Nature/autre.glb")]);
        let avant = jeu.clone();
        let e = completer_catalogue(
            &mut jeu,
            &editeur,
            &ids(&["rtl_chene", "rtl_ailleurs", "rtl_inconnu"]),
        )
        .expect_err("refus");
        assert_eq!(e.len(), 3, "{e:?}");
        assert!(
            e.iter()
                .any(|m| m.contains("rtl_inconnu") && m.contains("absente")),
            "{e:?}"
        );
        assert!(
            e.iter()
                .any(|m| m.contains("rtl_ailleurs") && m.contains("hors de")),
            "{e:?}"
        );
        assert!(
            e.iter()
                .any(|m| m.contains("rtl_chene") && m.contains("autre fichier")),
            "{e:?}"
        );
        assert_eq!(jeu, avant, "catalogue modifié malgré le refus");
    }

    /// `.glb` minimal (en-tête et JSON seulement) dont les images ont les `uris` données.
    fn glb_minimal(uris: &[&str]) -> Vec<u8> {
        let images: Vec<String> = uris.iter().map(|u| format!(r#"{{"uri":"{u}"}}"#)).collect();
        let mut json = format!(
            r#"{{"asset":{{"version":"2.0"}},"images":[{}]}}"#,
            images.join(",")
        )
        .into_bytes();
        while json.len() % 4 != 0 {
            json.push(b' ');
        }
        let mut v = Vec::new();
        v.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
        v.extend_from_slice(&2u32.to_le_bytes());
        v.extend_from_slice(&(20 + json.len() as u32).to_le_bytes());
        v.extend_from_slice(&(json.len() as u32).to_le_bytes());
        v.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
        v.extend_from_slice(&json);
        v
    }

    fn ecrire(chemin: &Path, octets: &[u8]) {
        std::fs::create_dir_all(chemin.parent().expect("parent")).expect("dossier");
        std::fs::write(chemin, octets).expect("fichier");
    }

    #[test]
    fn uri_resolue_sous_la_racine() {
        assert_eq!(
            resoudre_uri("11_Batiments/Superette/Superette.glb", "tex/a.png").as_deref(),
            Some("11_Batiments/Superette/tex/a.png")
        );
        assert_eq!(
            resoudre_uri(
                "11_Batiments/Superette/Superette.glb",
                "../../_textures/brique%20rouge.jpg"
            )
            .as_deref(),
            Some("_textures/brique rouge.jpg")
        );
        assert_eq!(resoudre_uri("a/m.glb", "../../x.png"), None, "hors de la racine");
        assert_eq!(resoudre_uri("a/m.glb", "/etc/x.png"), None);
        assert_eq!(resoudre_uri("a/m.glb", "https://exemple.invalid/x.png"), None);
        assert_eq!(resoudre_uri("a/m.glb", "c:x.png"), None);
        assert_eq!(resoudre_uri("a/m.glb", "x%2"), None, "encodage tronqué");
    }

    #[test]
    fn livraison_des_fiches_et_refus_si_manquant() {
        let d = dossier_temp("livraison");
        let (source, cible) = (d.join("source"), d.join("cible"));
        // Modèle de fiche avec une texture externe partagée (`../_textures`).
        ecrire(
            &source.join("11_Batiments/Superette/Superette.glb"),
            &glb_minimal(&["../_textures/brique.jpg", "data:image/png;base64,AA=="]),
        );
        ecrire(&source.join("11_Batiments/_textures/brique.jpg"), b"jpg");
        let mut livraison = BTreeSet::new();
        let mut erreurs = Vec::new();
        livrer(
            &source,
            &cible,
            "11_Batiments/Superette/Superette.glb",
            &mut livraison,
            &mut erreurs,
        );
        assert!(erreurs.is_empty(), "{erreurs:?}");
        let vers: Vec<PathBuf> = livraison.iter().map(|l| l.vers.clone()).collect();
        assert_eq!(
            vers,
            vec![
                cible.join("11_Batiments/Superette/Superette.glb"),
                cible.join("11_Batiments/_textures/brique.jpg")
            ]
        );
        // Modèle absent, texture externe absente : une erreur chacun (refus, pas de publication partielle).
        ecrire(
            &source.join("15_Garage/Garage.glb"),
            &glb_minimal(&["Garage_diff.png"]),
        );
        livrer(
            &source,
            &cible,
            "15_Garage/Garage.glb",
            &mut livraison,
            &mut erreurs,
        );
        livrer(
            &source,
            &cible,
            "buildings/absent.glb",
            &mut livraison,
            &mut erreurs,
        );
        assert_eq!(erreurs.len(), 2, "{erreurs:?}");
        assert!(
            erreurs.iter().any(|e| e.contains("Garage_diff.png")),
            "{erreurs:?}"
        );
        assert!(erreurs.iter().any(|e| e.contains("absent.glb")), "{erreurs:?}");
        // Texture hors de la racine : refusée.
        ecrire(&source.join("x/Sortie.glb"), &glb_minimal(&["../../dehors.png"]));
        let mut e2 = Vec::new();
        livrer(&source, &cible, "x/Sortie.glb", &mut livraison, &mut e2);
        assert!(e2.iter().any(|e| e.contains("refusé")), "{e2:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn copie_des_plantes_et_lod() {
        let d = dossier_temp("plantes");
        let (source, cible) = (d.join("source"), d.join("cible"));
        let rel = "props/07_Campagne_Nature/Trees/rtl_chene.glb";
        let dossier = source.join("props/07_Campagne_Nature/Trees");
        ecrire(&dossier.join("rtl_chene.glb"), &glb_minimal(&[]));
        ecrire(&dossier.join("rtl_chene_LOD1.glb"), &glb_minimal(&[]));
        let fichiers = fichiers_plante(&source, rel);
        assert_eq!(
            fichiers,
            vec![
                rel.to_owned(),
                "props/07_Campagne_Nature/Trees/rtl_chene_LOD1.glb".to_owned()
            ],
            "LOD2 absent : pas listé"
        );
        let mut livraison = BTreeSet::new();
        let mut erreurs = Vec::new();
        for f in &fichiers {
            livrer(&source, &cible, f, &mut livraison, &mut erreurs);
        }
        assert!(erreurs.is_empty(), "{erreurs:?}");
        let livraison: Vec<Livre> = livraison.into_iter().collect();
        assert_eq!(copier_livraison(&livraison), Ok((2, 0)));
        assert_eq!(std::fs::read(cible.join(rel)).expect("copié"), glb_minimal(&[]));
        assert_eq!(copier_livraison(&livraison), Ok((0, 2)), "déjà à jour");
        ecrire(&dossier.join("rtl_chene.glb"), &glb_minimal(&["data:x"]));
        assert_eq!(
            copier_livraison(&livraison),
            Ok((1, 1)),
            "modèle changé : recopié"
        );
        assert!(
            !cible.join(format!("{rel}.copie")).exists(),
            "pas de fichier temporaire laissé"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Dépôt git temporaire : `carte/paysage.json` en v1 (base), puis v2 sur la tête (le jeu ajoute un marqueur),
    /// `carte/relief.png` changé des deux côtés, `carte/routes.json` identique au disque.
    #[test]
    fn refus_si_la_carte_du_jeu_est_plus_recente() {
        let d = dossier_temp("changements");
        let depot = d.join("depot");
        std::fs::create_dir_all(&depot).expect("dossier");
        git(&depot, &["init", "-q", "-b", "main"]);
        ecrire(&depot.join("carte/paysage.json"), b"{\"marqueurs\":[]}\n");
        ecrire(&depot.join("carte/relief.png"), b"relief v1");
        ecrire(&depot.join("carte/routes.json"), b"[1]\n");
        ecrire(&depot.join("carte/exports/x.txt"), b"a");
        git(&depot, &["add", "-A"]);
        git(&depot, &["commit", "-q", "-m", "base"]);
        let base = git(&depot, &["rev-parse", "HEAD"]);
        ecrire(&depot.join("carte/paysage.json"), b"{\"marqueurs\":[\"H1\"]}\n");
        ecrire(&depot.join("carte/relief.png"), b"relief jeu");
        ecrire(&depot.join("carte/routes.json"), b"[2]\n");
        ecrire(&depot.join("carte/exports/x.txt"), b"b");
        git(&depot, &["add", "-A"]);
        git(&depot, &["commit", "-q", "-m", "jeu"]);
        // Disque de l'éditeur : paysage resté en base, relief changé à part, routes déjà à jour.
        let disque = d.join("disque");
        ecrire(&disque.join("paysage.json"), b"{\"marqueurs\":[]}\n");
        ecrire(&disque.join("relief.png"), b"relief editeur");
        ecrire(&disque.join("routes.json"), b"[2]\n");
        let c = changements_du_jeu(&depot, &base, "HEAD", &disque).expect("changements");
        assert_eq!(
            c,
            vec![
                ChangementJeu::Perdu("carte/paysage.json".into()),
                ChangementJeu::DesDeuxCotes("carte/relief.png".into()),
            ]
        );
        // Aucun changement du jeu depuis la base : rien à signaler.
        let tete = git(&depot, &["rev-parse", "HEAD"]);
        assert_eq!(changements_du_jeu(&depot, &tete, "HEAD", &disque), Ok(Vec::new()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn voie_directe_par_defaut() {
        assert_eq!(voie(None), Voie::Direct);
        assert_eq!(voie(Some("")), Voie::Direct);
        assert_eq!(voie(Some("0")), Voie::Direct);
        assert_eq!(voie(Some("oui")), Voie::Direct);
        assert_eq!(voie(Some("1")), Voie::Pr);
        assert_eq!(voie(Some(" 1 ")), Voie::Pr);
    }

    #[test]
    fn message_de_fin_et_refus() {
        let m = message_direct("abc123");
        assert!(m.contains("abc123"), "{m}");
        assert!(m.contains("publier-maj (Boss)"), "{m}");
        assert_eq!(refus_main_change(""), None);
        assert_eq!(refus_main_change("\n  \n"), None);
        let e = refus_main_change("carte/a.json\ncarte/b.json\n").expect("refus");
        assert!(e.contains("2 fichier(s)") && e.contains("carte/a.json"), "{e}");
        let beaucoup: String = (0..7).map(|i| format!("carte/{i}\n")).collect();
        assert!(refus_main_change(&beaucoup).expect("refus").contains(", …"));
    }

    /// Lance git dans `dossier` (identité de test locale), panique sur un échec.
    fn git(dossier: &Path, args: &[&str]) -> String {
        let mut tout = vec!["-c", "user.name=essai", "-c", "user.email=essai@exemple.invalid"];
        tout.extend(args);
        lancer(dossier, "git", &tout).expect("git")
    }

    /// Essai de la voie directe sur un dépôt nu temporaire (jamais le vrai dépôt du jeu) : envoi simple, `main`
    /// qui a bougé hors de la carte (rebase puis envoi), `main` qui a changé la carte (refus, rien de forcé).
    #[test]
    fn voie_directe_sur_depot_nu_temporaire() {
        let d = dossier_temp("direct");
        let origine = d.join("origine.git");
        std::fs::create_dir_all(&origine).expect("fichier de test");
        git(&origine, &["init", "--bare", "-b", "main"]);
        let url = origine.to_string_lossy().into_owned();
        let cloner = |nom: &str| {
            git(&d, &["clone", &url, nom]);
            let c = d.join(nom);
            git(&c, &["checkout", "-B", "main"]);
            c
        };
        let wt = cloner("wt");
        std::fs::create_dir_all(wt.join("carte")).expect("fichier de test");
        std::fs::write(wt.join("carte/a.json"), "1").expect("fichier de test");
        git(&wt, &["add", "-A"]);
        git(&wt, &["commit", "-m", "depart"]);
        git(&wt, &["push", "origin", "main"]);
        let autre = cloner("autre");
        let message = d.join("message.txt");
        std::fs::write(&message, "Carte : essai").expect("fichier de test");
        let sha_origine = || git(&origine, &["rev-parse", "main"]);
        // Mêmes options d'identité que `git()` pour le commit de `pousser_direct`.
        let identite = |c: &Path| {
            git(c, &["config", "user.name", "essai"]);
            git(c, &["config", "user.email", "essai@exemple.invalid"]);
        };
        identite(&wt);

        // 1. Envoi simple.
        let base = git(&wt, &["rev-parse", "HEAD"]);
        std::fs::write(wt.join("carte/a.json"), "2").expect("fichier de test");
        git(&wt, &["add", "-A"]);
        let sha = pousser_direct(&wt, &base, &message, &|_| {}).expect("envoi simple");
        assert_eq!(sha_origine(), sha);

        // 2. main a bougé hors de la carte : rebase, puis envoi.
        git(&autre, &["pull", "origin", "main"]);
        std::fs::write(autre.join("LISEZMOI.md"), "doc").expect("fichier de test");
        git(&autre, &["add", "-A"]);
        git(&autre, &["commit", "-m", "doc"]);
        git(&autre, &["push", "origin", "main"]);
        let base = git(&wt, &["rev-parse", "HEAD"]);
        std::fs::write(wt.join("carte/a.json"), "3").expect("fichier de test");
        git(&wt, &["add", "-A"]);
        let sha = pousser_direct(&wt, &base, &message, &|_| {}).expect("rebase puis envoi");
        assert_eq!(sha_origine(), sha);
        assert_eq!(git(&origine, &["show", "main:LISEZMOI.md"]), "doc");
        assert_eq!(git(&origine, &["show", "main:carte/a.json"]), "3");

        // 3. main a changé la carte : refus, origine intacte.
        git(&autre, &["pull", "origin", "main"]);
        std::fs::write(autre.join("carte/b.json"), "autre").expect("fichier de test");
        git(&autre, &["add", "-A"]);
        git(&autre, &["commit", "-m", "carte ailleurs"]);
        git(&autre, &["push", "origin", "main"]);
        let avant = sha_origine();
        let base = git(&wt, &["rev-parse", "HEAD"]);
        std::fs::write(wt.join("carte/a.json"), "4").expect("fichier de test");
        git(&wt, &["add", "-A"]);
        let e = pousser_direct(&wt, &base, &message, &|_| {}).expect_err("refus");
        assert!(
            e.contains("carte/b.json") && e.contains("rien n'est forcé"),
            "{e}"
        );
        assert_eq!(sha_origine(), avant, "rien n'est forcé sur l'origine");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn horodatage_utc() {
        assert_eq!(horodatage(0), "19700101-000000");
        // 2026-12-11 13:45:07 UTC.
        assert_eq!(horodatage(1_796_996_707), "20261211-134507");
        // 29 février 2024, 23:59:59.
        assert_eq!(horodatage(1_709_251_199), "20240229-235959");
    }

    #[test]
    fn fondations_refusees_tant_que_le_jeu_ne_les_lit_pas() {
        let mut carte = Carte::nouvelle(mcf_carte::Manifeste::nouveau("t", 512.0)).expect("carte");
        let mut b = mcf_carte::Batiment {
            empreinte: mcf_carte::batiments::empreinte_rectangle([0.0, 0.0], 10.0, 8.0, 0.0),
            niveaux: 2,
            hauteur_niveau_m: 3.0,
            famille: mcf_carte::Famille::Residentiel,
            origine: mcf_carte::Origine::Manuel,
            verrou: false,
            affectation: None,
            modele: None,
            decalage_y_m: 0.0,
            fondation: None,
        };
        carte.batiments.insert(Id::nouveau(), b.clone());
        assert_eq!(
            refus_fondations(&carte, false),
            None,
            "sans fondation : publiable"
        );
        b.fondation = Some(mcf_carte::batiments::Fondation::JUPE);
        carte.batiments.insert(Id::nouveau(), b);
        let e = refus_fondations(&carte, false).expect("refus");
        assert!(e.contains("1 bâtiment(s) avec fondation"), "{e}");
        assert_eq!(refus_fondations(&carte, true), None, "jeu à jour : publiable");
    }

    #[test]
    fn ecarts_par_genre() {
        let mut a = Inventaire::default();
        a.decor.insert(Id(1), "banc".into());
        a.decor.insert(Id(2), "lampadaire".into());
        a.batiments.insert(Id(10));
        let mut n = Inventaire::default();
        n.decor.insert(Id(2), "lampadaire".into());
        n.decor.insert(Id(3), "arbre".into());
        n.marqueurs.insert(Id(20), "Police".into());
        let e = ecarts(&a, &n);
        assert_eq!((e[0].ajoutes, e[0].retires.len()), (1, 1));
        assert!(e[0].retires[0].contains("banc"));
        assert_eq!((e[1].ajoutes, e[1].retires.len()), (0, 1));
        assert_eq!((e[2].ajoutes, e[2].retires.len()), (1, 0));
        let r = Rapport {
            ecarts: e,
            ..Default::default()
        };
        assert_eq!(r.retires(), 2);
        assert!(r.corps_pr().contains("bâtiment 000000000000000a"));
    }

    #[test]
    fn modeles_hors_catalogue() {
        let mut inv = Inventaire::default();
        inv.decor.insert(Id(1), "banc".into());
        inv.decor.insert(Id(2), "inconnu".into());
        inv.decor.insert(Id(3), "inconnu".into());
        let catalogue: BTreeSet<String> = ["banc".to_owned()].into();
        assert_eq!(modeles_absents(&inv, &catalogue), vec!["inconnu".to_owned()]);
    }

    #[test]
    fn racine_des_collisions() {
        let d = dossier_temp("collisions");
        assert!(verifier_racine_collisions(&d.join("absente")).is_err());
        std::fs::create_dir_all(d.join("banque")).expect("fichier de test");
        std::fs::write(d.join("banque/banque-col.glb"), [0u8; 16]).expect("fichier de test");
        std::fs::write(d.join("LISEZMOI.md"), "notice").expect("fichier de test");
        assert_eq!(verifier_racine_collisions(&d), Ok(()));
        std::fs::write(d.join("trop.glb"), vec![0u8; COLLISION_FICHIER_MAX as usize + 1])
            .expect("fichier de test");
        assert!(verifier_racine_collisions(&d).is_err(), "fichier trop gros");
        std::fs::remove_file(d.join("trop.glb")).expect("fichier de test");
        std::fs::write(d.join("script.exe"), [0u8; 4]).expect("fichier de test");
        assert!(verifier_racine_collisions(&d).is_err(), "extension refusée");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn copie_sans_exports_ni_references() {
        let d = dossier_temp("copie");
        let src = d.join("carte");
        std::fs::create_dir_all(src.join("relief")).expect("fichier de test");
        std::fs::create_dir_all(src.join("exports")).expect("fichier de test");
        std::fs::create_dir_all(src.join("references")).expect("fichier de test");
        std::fs::write(src.join("carte.mcfcarte.json"), "{}").expect("fichier de test");
        std::fs::write(src.join("relief/0.bin"), [1u8, 2]).expect("fichier de test");
        std::fs::write(src.join("exports/plan.png"), [0u8]).expect("fichier de test");
        std::fs::write(src.join("references/calque.png"), [0u8]).expect("fichier de test");
        let cible = d.join("wt/carte");
        std::fs::create_dir_all(&cible).expect("fichier de test");
        std::fs::write(cible.join("ancien.json"), "x").expect("fichier de test");
        assert_eq!(copier_carte(&src, &cible), Ok(2));
        assert!(cible.join("relief/0.bin").is_file());
        assert!(
            !cible.join("ancien.json").exists(),
            "l'ancienne carte est remplacée"
        );
        assert!(!cible.join("exports").exists());
        assert!(!cible.join("references").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn depot_et_worktree() {
        let d = dossier_temp("depot");
        let depot = d.join("Jeu");
        std::fs::create_dir_all(depot.join(".git")).expect("fichier de test");
        std::fs::create_dir_all(depot.join("assets")).expect("fichier de test");
        std::fs::write(depot.join("assets").join(mcf_monde::FICHIER_BIBLIOTHEQUE), "{}")
            .expect("fichier de test");
        std::fs::create_dir_all(depot.join("carte")).expect("fichier de test");
        assert_eq!(
            trouver_depot(Some(&depot.join("carte")), None),
            Some(depot.clone())
        );
        assert_eq!(
            trouver_depot(Some(&depot.join("carte")), Some("  ".into())),
            Some(depot.clone()),
            "variable vide : ignorée"
        );
        assert_eq!(
            trouver_depot(None, Some("X:/autre".into())),
            Some(PathBuf::from("X:/autre"))
        );
        assert_eq!(trouver_depot(Some(&d.join("ailleurs")), None), None);
        assert_eq!(dossier_worktree(&depot), d.join("Jeu-publication"));
        let _ = std::fs::remove_dir_all(&d);
    }
}

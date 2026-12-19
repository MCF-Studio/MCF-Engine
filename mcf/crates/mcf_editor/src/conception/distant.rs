//! Pilotage de l'éditeur par l'IA (spec `docs/SPEC_MCP_LSP_MOTEUR.md` §1), feature `remote`, option `--remote`.
//!
//! Le pont MCP (`mcf_mcp`) se connecte en TCP sur `127.0.0.1`, envoie **une** requête JSON sur une ligne et reçoit
//! **une** réponse sur une ligne, puis la connexion est fermée :
//!
//! ```text
//! → {"jeton": "…", "id": 1, "methode": "mcf.etat", "params": {}}
//! ← {"id": 1, "resultat": {…}}          ou   {"id": 1, "erreur": "…"}
//! ```
//!
//! Pourquoi pas le transport HTTP de `bevy_remote` : ses méthodes ne voient pas les en-têtes de la requête (aucun
//! jeton, aucun contrôle de `Host` possible), et il expose l'écriture brute des composants, contraire à « une seule
//! voie d'écriture ». Ici, pas de HTTP du tout : une page web qui viserait le port envoie `POST / HTTP/1.1`, ligne
//! refusée (JSON illisible), et ne lit jamais la réponse.
//!
//! Sécurité (modèle de permissions de la spec) :
//! - écoute sur `127.0.0.1` seulement, port choisi par le système ;
//! - jeton aléatoire de 256 bits par session, comparé en temps constant, écrit dans un fichier de session du dossier
//!   de l'utilisateur (`%LOCALAPPDATA%\MCF-Engine\remote\editeur.json`, droits 600 sous Unix), effacé à la fermeture ;
//! - liste fermée de méthodes. `mcf.commande` est la seule qui écrit dans la carte : chaque action passe par les
//!   mêmes fonctions que l'interface (mêmes validations), devient **une étape d'historique annulable**, et est refusée
//!   avec `--remote-lecture-seule`. Aucune suppression de fichier ; `enregistrer` n'écrit que dans le dossier du
//!   projet déjà ouvert ;
//! - plafonds : requête de 64 Kio, captures de 1280 px de côté au plus, une connexion traitée à la fois.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{Mutex, mpsc},
    time::Duration,
};

use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
    render::{
        diagnostic::RenderDiagnosticsPlugin,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    window::PrimaryWindow,
};
use mcf_carte::Id;
use serde_json::{Value, json};

use super::{
    Disposition, Edition, OptionsDistant, Projet, Selection, ZoneVues,
    camera::{Orbite, Vue, VuePlan, rect_de},
};

/// Méthodes acceptées (liste fermée).
pub const METHODES: [&str; 5] = [
    "mcf.etat",
    "mcf.capture",
    "mcf.camera",
    "mcf.lister",
    "mcf.commande",
];

/// Nombre maximal d'éléments renvoyés par `mcf.lister`, par catégorie.
const LISTE_MAX: usize = 200;
/// Nombre maximal de points d'un tracé reçu.
const POINTS_MAX: usize = 500;

/// `--remote-lecture-seule`.
#[derive(Resource)]
struct LectureSeule(bool);

/// Taille maximale d'une requête (octets).
const TAILLE_MAX_REQUETE: u64 = 64 * 1024;
/// Côté maximal d'une capture (pixels).
pub const CAPTURE_MAX_PX: u32 = 1280;
/// Côté par défaut d'une capture (pixels) : ~10 % des jetons d'une capture d'écran 2560 × 1440.
pub const CAPTURE_DEFAUT_PX: u32 = 768;
/// Attente maximale de la réponse de l'éditeur (une capture prend quelques images).
const ATTENTE_REPONSE: Duration = Duration::from_secs(15);

/// Une requête transmise au monde Bevy.
struct Requete {
    methode: String,
    params: Value,
    reponse: mpsc::Sender<Result<Value, String>>,
}

/// File des requêtes reçues par le fil d'écoute.
#[derive(Resource)]
struct Boite(Mutex<mpsc::Receiver<Requete>>);

/// Fichier de session : effacé quand l'application se ferme (le jeton ne survit pas à la session).
#[derive(Resource)]
struct FichierSession(PathBuf);

impl Drop for FichierSession {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Dossier des fichiers de session, propre à l'utilisateur. Même règle dans `mcf_mcp`.
pub fn dossier_session() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("state")))?;
    Some(base.join("MCF-Engine").join("remote"))
}

/// Ajoute le pilotage à l'application : ouvre le port, écrit le fichier de session, installe le système qui répond.
/// En cas d'échec (port, fichier), l'éditeur démarre sans pilotage et le dit dans la console.
pub fn installer(app: &mut App, options: OptionsDistant) {
    match demarrer() {
        Ok((boite, fichier, port)) => {
            info!(
                "Pilotage par l'IA actif sur 127.0.0.1:{port} (session : {}){}",
                fichier.0.display(),
                if options.lecture_seule {
                    ", lecture seule"
                } else {
                    ""
                }
            );
            if !app.is_plugin_added::<FrameTimeDiagnosticsPlugin>() {
                app.add_plugins(FrameTimeDiagnosticsPlugin::default());
            }
            // Temps CPU / GPU de chaque passe de rendu (`render/<passe>/elapsed_*`), lus par `mcf.etat` : `image_ms`
            // seul ne dit rien du coût quand l'image attend la synchro de l'écran (plafond vers 60 Hz).
            if !app.is_plugin_added::<RenderDiagnosticsPlugin>() {
                app.add_plugins(RenderDiagnosticsPlugin);
            }
            app.insert_resource(boite)
                .insert_resource(fichier)
                .insert_resource(LectureSeule(options.lecture_seule))
                .add_systems(Update, repondre.in_set(crate::moteur::CARTE));
        }
        Err(e) => error!("Pilotage par l'IA impossible : {e}"),
    }
}

fn demarrer() -> Result<(Boite, FichierSession, u16), String> {
    let ecoute =
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| format!("ouverture du port : {e}"))?;
    let port = ecoute.local_addr().map_err(|e| e.to_string())?.port();
    let mut octets = [0u8; 32];
    getrandom::fill(&mut octets).map_err(|e| format!("aléa du système indisponible : {e}"))?;
    let jeton: String = octets.iter().map(|o| format!("{o:02x}")).collect();

    let dossier = dossier_session().ok_or("dossier de l'utilisateur introuvable (LOCALAPPDATA / HOME)")?;
    std::fs::create_dir_all(&dossier).map_err(|e| format!("{} : {e}", dossier.display()))?;
    let chemin = dossier.join("editeur.json");
    let contenu = json!({
        "programme": "mcf_editor",
        "pid": std::process::id(),
        "port": port,
        "jeton": jeton,
    });
    ecrire_prive(&chemin, contenu.to_string().as_bytes())
        .map_err(|e| format!("{} : {e}", chemin.display()))?;

    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("mcf-remote".into())
        .spawn(move || ecouter(&ecoute, &jeton, &tx))
        .map_err(|e| e.to_string())?;
    Ok((Boite(Mutex::new(rx)), FichierSession(chemin), port))
}

/// Écrit un fichier lisible par l'utilisateur seul (Unix : 600 ; Windows : le dossier local de l'utilisateur n'est
/// lisible que par lui et les administrateurs).
fn ecrire_prive(chemin: &std::path::Path, octets: &[u8]) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(chemin)?.write_all(octets)
}

/// Fil d'écoute : une connexion à la fois, une requête par connexion.
fn ecouter(ecoute: &TcpListener, jeton: &str, tx: &mpsc::Sender<Requete>) {
    for flux in ecoute.incoming() {
        let Ok(flux) = flux else { continue };
        if servir(flux, jeton, tx).is_err() {
            // Client parti ou trop lent : rien à faire, on passe au suivant.
        }
    }
}

fn servir(flux: TcpStream, jeton: &str, tx: &mpsc::Sender<Requete>) -> std::io::Result<()> {
    if !flux.peer_addr()?.ip().is_loopback() {
        return Ok(());
    }
    flux.set_read_timeout(Some(Duration::from_secs(5)))?;
    flux.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut ligne = String::new();
    BufReader::new((&flux).take(TAILLE_MAX_REQUETE)).read_line(&mut ligne)?;
    let reponse = traiter(&ligne, jeton, tx);
    let mut flux = flux;
    flux.write_all(reponse.to_string().as_bytes())?;
    flux.write_all(b"\n")?;
    flux.flush()
}

/// Comparaison en temps constant (longueurs publiques : le jeton fait toujours 64 caractères).
fn egal_temps_constant(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Vérifie la requête, la passe au monde Bevy et attend sa réponse.
fn traiter(ligne: &str, jeton: &str, tx: &mpsc::Sender<Requete>) -> Value {
    let Ok(v) = serde_json::from_str::<Value>(ligne.trim_end()) else {
        return json!({ "id": null, "erreur": "requête illisible (une ligne JSON attendue)" });
    };
    let id = v.get("id").cloned().unwrap_or(Value::Null);
    let erreur = |m: &str| json!({ "id": id, "erreur": m });
    let jeton_ok = v
        .get("jeton")
        .and_then(Value::as_str)
        .is_some_and(|j| egal_temps_constant(j.as_bytes(), jeton.as_bytes()));
    if !jeton_ok {
        // Freine les essais en série.
        std::thread::sleep(Duration::from_millis(250));
        return erreur("jeton refusé");
    }
    let Some(methode) = v.get("methode").and_then(Value::as_str) else {
        return erreur("champ « methode » manquant");
    };
    if !METHODES.contains(&methode) {
        return erreur(&format!(
            "méthode inconnue « {methode} » (connues : {})",
            METHODES.join(", ")
        ));
    }
    let (rtx, rrx) = mpsc::channel();
    let requete = Requete {
        methode: methode.to_owned(),
        params: v.get("params").cloned().unwrap_or(Value::Null),
        reponse: rtx,
    };
    if tx.send(requete).is_err() {
        return erreur("l'éditeur se ferme");
    }
    match rrx.recv_timeout(ATTENTE_REPONSE) {
        Ok(Ok(r)) => json!({ "id": id, "resultat": r }),
        Ok(Err(e)) => erreur(&e),
        Err(_) => erreur("l'éditeur n'a pas répondu à temps"),
    }
}

/// Répond aux requêtes en attente (au plus quelques-unes par image).
fn repondre(
    mut commands: Commands,
    boite: Res<Boite>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
    mut orbite: ResMut<Orbite>,
    mut plan: ResMut<VuePlan>,
    zone: Res<ZoneVues>,
    window: Single<&Window, With<PrimaryWindow>>,
    diagnostics: Res<DiagnosticsStore>,
    lecture_seule: Res<LectureSeule>,
    catalogue: Res<super::modeles::Catalogue>,
    biblio: Res<super::bibliotheque::Catalogue>,
    maillees: Query<&ViewVisibility, With<Mesh3d>>,
) {
    let Ok(rx) = boite.0.lock() else { return };
    for _ in 0..8 {
        let Ok(r) = rx.try_recv() else { break };
        let resultat = match r.methode.as_str() {
            "mcf.etat" => {
                let mut v = etat(&mut projet, &edition, &orbite, &plan, &zone, &diagnostics);
                // Entités maillées du monde principal (toutes / visibles à l'image précédente) : coût de
                // l'extraction de rendu, mesure demandée par Boss pour la végétation (N3).
                let visibles = maillees.iter().filter(|x| x.get()).count();
                v["mesures"]["entites_maillees"] = json!(maillees.iter().len());
                v["mesures"]["entites_maillees_visibles"] = json!(visibles);
                Ok(v)
            }
            "mcf.camera" => camera(&r.params, &mut projet, &mut edition, &mut orbite, &mut plan),
            "mcf.capture" => match preparer_capture(&r.params, &zone, &edition, window.scale_factor()) {
                Ok((rect, cote, vue)) => {
                    let reponse = r.reponse;
                    commands.spawn(Screenshot::primary_window()).observe(
                        move |ev: On<ScreenshotCaptured>| {
                            let _ = reponse.send(encoder_capture(&ev.image, rect, cote, vue));
                        },
                    );
                    continue;
                }
                Err(e) => Err(e),
            },
            "mcf.lister" => lister(&r.params, &mut projet, &biblio, &catalogue),
            "mcf.commande" if lecture_seule.0 => {
                Err("éditeur lancé en lecture seule (--remote-lecture-seule)".into())
            }
            "mcf.commande" => {
                let r = commande(&r.params, &mut projet, &mut edition, &catalogue, &biblio);
                super::outils::nettoyer_selection(&projet, &mut edition);
                if let Ok(v) = &r
                    && let Some(m) = v.get("message").and_then(Value::as_str)
                {
                    projet.info(format!("IA : {m}"));
                }
                r
            }
            m => Err(format!("méthode inconnue « {m} »")),
        };
        let _ = r.reponse.send(resultat);
    }
}

fn p2(p: [f64; 2]) -> Value {
    json!([arrondi(p[0]), arrondi(p[1])])
}

/// Arrondi au centimètre : des réponses courtes (jetons).
fn arrondi(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn nom_disposition(d: Disposition) -> &'static str {
    match d {
        Disposition::Plan => "plan",
        Disposition::Perspective => "perspective",
        Disposition::Partagee => "partagee",
    }
}

fn selection_json(s: &Selection) -> Value {
    match s {
        Selection::Rien => json!({ "type": "rien" }),
        Selection::Batiments(ids) => json!({
            "type": "batiments",
            "ids": ids.iter().take(50).map(Id::to_string).collect::<Vec<_>>(),
            "nombre": ids.len(),
        }),
        Selection::Troncon(id) => json!({ "type": "troncon", "id": id.to_string() }),
        Selection::Quartier(id) => json!({ "type": "quartier", "id": id.to_string() }),
        Selection::LigneElectrique(id) => {
            json!({ "type": "ligne_electrique", "id": id.to_string() })
        }
        Selection::Marqueur(id) => json!({ "type": "marqueur", "id": id.to_string() }),
        Selection::Riviere(id) => json!({ "type": "riviere", "id": id.to_string() }),
        Selection::Grotte(id) => json!({ "type": "souterrain", "id": id.to_string() }),
        Selection::Objets(ids) => json!({
            "type": "objets",
            "ids": ids.iter().take(50).map(Id::to_string).collect::<Vec<_>>(),
            "nombre": ids.len(),
        }),
        // Arbre ou buisson de la nature (E6 point 3) : position au pied, en mètres.
        Selection::Plante(v) => json!({
            "type": "plante",
            "x": f64::from(v.plante.x_cm) / 100.0,
            "z": f64::from(v.plante.z_cm) / 100.0,
        }),
    }
}

/// `mcf.etat` : la carte ouverte et l'état de l'éditeur, en JSON compact. Les noms (carte, voies) sont des données
/// de la carte, non fiables : le pont les marque comme telles.
fn etat(
    projet: &mut Projet,
    edition: &Edition,
    orbite: &Orbite,
    plan: &VuePlan,
    zone: &ZoneVues,
    diagnostics: &DiagnosticsStore,
) -> Value {
    let ilots = projet.carte.derive().ilots.len();
    let c = &projet.carte;
    let m = &c.manifeste;
    let (a, b) = m.bornes();
    let image_ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.smoothed());
    let vues: Vec<&str> = [Vue::Plan, Vue::Perspective]
        .into_iter()
        .filter(|v| rect_de(*v, zone.rect, edition.disposition).is_some())
        .map(|v| if v == Vue::Plan { "plan" } else { "3d" })
        .collect();
    json!({
        "carte": {
            "nom": m.nom,
            "dossier": c.dossier.as_ref().map(|d| d.display().to_string()),
            "taille_m": m.taille_m,
            "bornes_m": [p2(a), p2(b)],
            "altitudes_m": [m.altitude_min_m, m.altitude_max_m],
            "niveau_eau_m": m.niveau_eau_m,
            "modifications_non_enregistrees": !c.sale.propre(),
        },
        "compteurs": {
            "noeuds": c.reseau.noeuds.len(),
            "troncons": c.reseau.troncons.len(),
            "troncons_nommes": c.reseau.troncons.values().filter(|t| t.nom.is_some()).count(),
            "lignes_electriques": c.reseau.lignes_electriques.len(),
            "marqueurs": c.paysage.marqueurs.len(),
            "rivieres": c.paysage.rivieres.len(),
            "souterrains": c.paysage.grottes.len(),
            "ilots": ilots,
            "affectations": c.quartiers.affectations.len(),
            "zones_libres": c.quartiers.zones.len(),
            "batiments": c.batiments.len(),
            "batiments_modelises": c.batiments.values().filter(|b| b.modele.is_some()).count(),
            "calques_reference": c.references.references.len(),
            "calques_objets": c.calques.len(),
        },
        "edition": {
            "etape": edition.etape.nom(),
            "outil": format!("{:?}", edition.outil),
            "selection": selection_json(&edition.selection),
            "points_en_cours": edition.points.len(),
            "disposition": nom_disposition(edition.disposition),
            "vues_affichees": vues,
            "promenade": edition.promenade,
            "navigation": edition.navigation,
            "conduite": edition.conduite,
            "vol": edition.vol,
            "conflits": edition.conflits.len(),
        },
        "message": { "texte": projet.message, "erreur": projet.erreur },
        "cameras": {
            "plan": { "centre": [arrondi(plan.centre.x.into()), arrondi(plan.centre.y.into())],
                      "m_par_px": arrondi(plan.m_par_px.into()) },
            "3d": {
                "cible": [arrondi(orbite.cible.x.into()), arrondi(orbite.cible.y.into()), arrondi(orbite.cible.z.into())],
                "distance_m": arrondi(orbite.distance.into()),
                "lacet_deg": arrondi(orbite.lacet.to_degrees().into()),
                "tangage_deg": arrondi(orbite.tangage.to_degrees().into()),
            },
        },
        "mesures": {
            "image_ms": image_ms.map(arrondi),
            // Pire image de l'historique du diagnostic (quelques dizaines d'images) : à-coups (cuisson d'imposteur).
            "image_ms_pire": diagnostics
                .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
                .and_then(|d| d.values().copied().reduce(f64::max))
                .map(arrondi),
            "scene_ms": arrondi(edition.duree_scene_ms),
            "rendu": rendu_json(diagnostics),
        },
        "nature": nature_json(&edition.nature_flux),
    })
}

/// Une mesure de rendu est « fraîche » si elle date de moins de ce délai avant la plus récente : une passe qui ne
/// tourne plus (cuisson unique d'un imposteur) laisse sa dernière valeur dans le `DiagnosticsStore`.
const FRAICHEUR_RENDU: Duration = Duration::from_secs(1);

/// Passes GPU renvoyées par `mcf.etat` (les plus coûteuses).
const PASSES_GPU_MAX: usize = 12;

/// Temps de rendu lissés (`RenderDiagnosticsPlugin`) : totaux CPU / GPU des passes de premier niveau et passes GPU
/// les plus coûteuses. `null` : mesure indisponible (temps GPU : Vulkan / DX12 seulement, requêtes d'horodatage).
fn rendu_json(diagnostics: &DiagnosticsStore) -> Value {
    let rendu: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.path().as_str().starts_with("render/"))
        .filter_map(|d| Some((d.path().as_str(), d.measurement()?.time, d.smoothed()?)))
        .collect();
    let Some(recente) = rendu.iter().map(|(_, t, _)| *t).max() else {
        return Value::Null;
    };
    let frais: Vec<(&str, f64)> = rendu
        .into_iter()
        .filter(|(_, t, _)| recente.saturating_duration_since(*t) <= FRAICHEUR_RENDU)
        .map(|(p, _, v)| (p, v))
        .collect();
    let totaux = mcf_bench::aggregate_render(frais.iter().copied());
    let mut passes = mcf_bench::gpu_par_passe(frais.iter().copied());
    passes.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    passes.truncate(PASSES_GPU_MAX);
    json!({
        "cpu_ms": totaux.cpu_ms.map(arrondi),
        "gpu_ms": totaux.gpu_ms.map(arrondi),
        "triangles": totaux.triangles.map(f64::round),
        "passes_gpu_ms": passes
            .into_iter()
            .map(|(p, v)| json!([p, arrondi(v)]))
            .collect::<Vec<_>>(),
    })
}

/// Bilan du streaming de la végétation : par couche, plantes vivantes, chunks vivants, en attente de création et de
/// retrait ; tâches en vol et résultats en attente du budget.
fn nature_json(b: &super::nature_flux::BilanNature) -> Value {
    let couche = |c: &mcf_monde::rendu::nature::BilanCouche| {
        json!({
            "instances": c.instances,
            "chunks": c.chunks,
            "file": c.file,
            "retraits": c.retraits,
            "lots": c.lots,
            "instances_lots": c.instances_lots,
            "entites_proches": c.entites_proches,
        })
    };
    json!({
        "arbres": couche(&b.couches[0]),
        "buissons": couche(&b.couches[1]),
        "herbe": couche(&b.couches[2]),
        "taches": b.taches,
        "prets": b.prets,
        "modeles": b.modeles,
        "imposteurs": b.imposteurs,
        "cuissons": b.cuissons,
    })
}

fn nombre(params: &Value, cle: &str) -> Result<Option<f64>, String> {
    match params.get(cle) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .or_else(|| v.as_str().and_then(|t| t.trim().parse().ok()))
            .filter(|x| x.is_finite())
            .map(Some)
            .ok_or_else(|| format!("« {cle} » doit être un nombre fini")),
    }
}

/// Centre d'un élément de la carte (bâtiment, tronçon, affectation, zone libre).
fn centre_element(projet: &Projet, id: &str) -> Result<[f64; 2], String> {
    let id: Id = id
        .to_owned()
        .try_into()
        .map_err(|_| format!("identifiant invalide « {id} »"))?;
    let c = &projet.carte;
    let moyenne = |pts: &[[f64; 2]]| {
        let n = pts.len().max(1) as f64;
        let s = pts.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
        [s[0] / n, s[1] / n]
    };
    if let Some(b) = c.batiments.get(&id) {
        return Ok(moyenne(&b.empreinte));
    }
    if let Some(t) = c.reseau.troncons.get(&id) {
        return t
            .points
            .get(t.points.len() / 2)
            .copied()
            .ok_or("tronçon sans point".into());
    }
    if let Some(a) = c.quartiers.affectations.get(&id) {
        return Ok(a.repere);
    }
    if let Some(z) = c.quartiers.zones.get(&id) {
        return Ok(moyenne(&z.polygone));
    }
    Err(format!("aucun élément d'identifiant {id}"))
}

/// `mcf.camera` : place les caméras (aucune écriture dans la carte). Paramètres, tous facultatifs :
/// `disposition` (`plan`, `perspective`, `partagee`), `cible` `[x, z]` ou `element` (identifiant), `distance_m`,
/// `lacet_deg`, `tangage_deg` (3D), `m_par_px` (Plan).
fn camera(
    params: &Value,
    projet: &mut Projet,
    edition: &mut Edition,
    orbite: &mut Orbite,
    plan: &mut VuePlan,
) -> Result<Value, String> {
    if !params.is_object() && !params.is_null() {
        return Err("paramètres : un objet JSON attendu".into());
    }
    if let Some(d) = params.get("disposition") {
        edition.disposition = match d.as_str() {
            Some("plan") => Disposition::Plan,
            Some("perspective" | "3d") => Disposition::Perspective,
            Some("partagee") => Disposition::Partagee,
            _ => return Err("« disposition » : plan, perspective ou partagee".into()),
        };
    }
    let cible = match (params.get("cible"), params.get("element").and_then(Value::as_str)) {
        (Some(_), Some(_)) => return Err("donner « cible » ou « element », pas les deux".into()),
        (Some(c), None) => {
            let xz = c
                .as_array()
                .filter(|a| a.len() == 2)
                .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?]))
                .filter(|p| p.iter().all(|v| v.is_finite()))
                .ok_or("« cible » : [x, z] en mètres")?;
            Some(xz)
        }
        (None, Some(id)) => Some(centre_element(projet, id)?),
        (None, None) => None,
    };
    let (a, b) = projet.carte.manifeste.bornes();
    let cote = (b[0] - a[0]).max(b[1] - a[1]);
    if let Some(p) = cible {
        // Un peu de marge autour de la carte, pas plus : une cible lointaine ne montrerait que le vide.
        let marge = cote * 0.1;
        let p = [
            p[0].clamp(a[0] - marge, b[0] + marge),
            p[1].clamp(a[1] - marge, b[1] + marge),
        ];
        let h = if projet.carte.manifeste.contient(p) {
            projet.carte.derive().terrain.hauteur(p)
        } else {
            0.0
        };
        orbite.cible = Vec3::new(p[0] as f32, h as f32, p[1] as f32);
        orbite.elevation = 0.0;
        plan.centre = Vec2::new(p[0] as f32, p[1] as f32);
    }
    if let Some(d) = nombre(params, "distance_m")? {
        orbite.distance = d.clamp(5.0, 20_000.0) as f32;
    }
    if let Some(l) = nombre(params, "lacet_deg")? {
        orbite.lacet = (l as f32).to_radians();
    }
    if let Some(t) = nombre(params, "tangage_deg")? {
        orbite.tangage = (t as f32).to_radians().clamp(0.05, 1.55);
    }
    if let Some(m) = nombre(params, "m_par_px")? {
        plan.m_par_px = m.clamp(0.01, cote / 100.0) as f32;
    }
    Ok(json!({
        "disposition": nom_disposition(edition.disposition),
        "plan": { "centre": [arrondi(plan.centre.x.into()), arrondi(plan.centre.y.into())],
                  "m_par_px": arrondi(plan.m_par_px.into()) },
        "3d": {
            "cible": [arrondi(orbite.cible.x.into()), arrondi(orbite.cible.y.into()), arrondi(orbite.cible.z.into())],
            "distance_m": arrondi(orbite.distance.into()),
            "lacet_deg": arrondi(orbite.lacet.to_degrees().into()),
            "tangage_deg": arrondi(orbite.tangage.to_degrees().into()),
        },
    }))
}

/// Point `[x, z]` d'un paramètre.
/// Tableau JSON d'un paramètre. Certains clients MCP transmettent un tableau sous forme de texte (`"[1, 2]"`) : il
/// est relu comme JSON (texte borné), jamais interprété autrement.
fn tableau(params: &Value, cle: &str) -> Option<Vec<Value>> {
    match params.get(cle)? {
        Value::Array(a) => Some(a.clone()),
        Value::String(t) if t.len() <= 64 * 1024 => match serde_json::from_str::<Value>(t).ok()? {
            Value::Array(a) => Some(a),
            _ => None,
        },
        _ => None,
    }
}

fn point(params: &Value, cle: &str) -> Result<[f64; 2], String> {
    tableau(params, cle)
        .as_ref()
        .filter(|a| a.len() == 2)
        .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?]))
        .filter(|p| p.iter().all(|v| v.is_finite()))
        .ok_or_else(|| format!("« {cle} » : [x, z] en mètres"))
}

/// Liste de points `[[x, z], …]` d'un paramètre.
fn points(params: &Value, cle: &str) -> Result<Vec<[f64; 2]>, String> {
    let a = tableau(params, cle).ok_or_else(|| format!("« {cle} » : liste de points [[x, z], …]"))?;
    if a.len() > POINTS_MAX {
        return Err(format!("« {cle} » : {POINTS_MAX} points au plus"));
    }
    a.iter()
        .map(|p| point(&json!({ "p": p }), "p").map_err(|_| format!("« {cle} » : point invalide {p}")))
        .collect()
}

/// Valeur d'une énumération sérialisée (classe de route, famille, densité), avec la liste des valeurs admises.
fn enumeration<T: serde::de::DeserializeOwned + serde::Serialize + Copy>(
    params: &Value,
    cle: &str,
    toutes: &[T],
) -> Result<T, String> {
    let v = params.get(cle).cloned().unwrap_or(Value::Null);
    serde_json::from_value(v).map_err(|_| {
        let noms: Vec<String> = toutes
            .iter()
            .filter_map(|t| serde_json::to_value(t).ok())
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        format!("« {cle} » : une valeur parmi {}", noms.join(", "))
    })
}

/// Filtre d'emprise et page d'une liste : `autour` [x, z] + `rayon_m` (les plus proches d'abord), `debut`.
struct Page {
    autour: Option<[f64; 2]>,
    rayon: f64,
    debut: usize,
}

impl Page {
    fn lire(params: &Value) -> Result<Self, String> {
        Ok(Self {
            autour: match params.get("autour") {
                Some(_) => Some(point(params, "autour")?),
                None => None,
            },
            rayon: nombre(params, "rayon_m")?.unwrap_or(f64::INFINITY),
            debut: nombre(params, "debut")?.unwrap_or(0.0).max(0.0) as usize,
        })
    }

    /// Garde les éléments dans l'emprise, triés par distance si `autour` est donné, puis découpe la page.
    /// Renvoie (éléments de la page, nombre dans l'emprise).
    fn appliquer<T>(&self, elements: impl Iterator<Item = (mcf_geo::P2, T)>) -> (Vec<T>, usize) {
        let mut v: Vec<(f64, T)> = elements
            .map(|(p, e)| (self.autour.map_or(0.0, |a| mcf_geo::distance(a, p)), e))
            .filter(|(d, _)| *d <= self.rayon)
            .collect();
        if self.autour.is_some() {
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        let n = v.len();
        (
            v.into_iter()
                .skip(self.debut)
                .take(LISTE_MAX)
                .map(|(_, e)| e)
                .collect(),
            n,
        )
    }
}

/// Identifiants d'une liste de paramètres (au plus `LISTE_MAX`).
fn identifiants(params: &Value, cle: &str) -> Result<Vec<Id>, String> {
    let Some(v) = tableau(params, cle) else {
        return Ok(Vec::new());
    };
    v.iter()
        .take(LISTE_MAX)
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .and_then(|s| Id::try_from(s).ok())
                .ok_or_else(|| format!("« {cle} » : identifiant invalide {v}"))
        })
        .collect()
}

/// Un objet de la bibliothèque en JSON : où il est rangé, s'il se pose comme un bâtiment (fiche), si son modèle
/// est présent sur le disque.
fn objet_json(
    b: &mcf_carte::Bibliotheque,
    p: mcf_carte::bibliotheque::Place,
    fiches: &super::modeles::Catalogue,
) -> Option<Value> {
    let o = b.objet(p)?;
    let (s, f) = (&b.sections[p.0], &b.sections[p.0].familles[p.1]);
    let fiche = super::bibliotheque::fiche_de(o, fiches).and_then(|i| fiches.fiches.get(i));
    let present = super::bibliotheque::racine_assets()
        .join(super::bibliotheque::DOSSIER)
        .join(&o.fichier)
        .is_file();
    Some(json!({
        "id": o.id,
        "nom": o.nom,
        "section": s.id,
        "famille": f.nom,
        "batiment": fiche.map(|f| f.id.clone()),
        "present": present,
    }))
}

/// `mcf.lister` {quoi: "bibliotheque"} : sans autre paramètre, les sections et leurs familles (avec le nombre
/// d'objets) ; `recherche` (mots en français ou en anglais) ou `section` (identifiant, `debut` pour la suite) : les
/// objets, `LISTE_MAX` au plus par appel.
fn lister_bibliotheque(
    params: &Value,
    biblio: &super::bibliotheque::Catalogue,
    fiches: &super::modeles::Catalogue,
) -> Result<Value, String> {
    let b = biblio.biblio.as_ref().ok_or_else(|| {
        format!(
            "bibliothèque absente : {}",
            biblio.erreur.as_deref().unwrap_or("?")
        )
    })?;
    if let Some(r) = params.get("recherche").and_then(Value::as_str) {
        let places = b.chercher(r, LISTE_MAX);
        let v: Vec<Value> = places.iter().filter_map(|p| objet_json(b, *p, fiches)).collect();
        return Ok(json!({ "recherche": r, "trouves": v.len(), "objets": v }));
    }
    if let Some(id) = params.get("section").and_then(Value::as_str) {
        let (i, s) = b
            .sections
            .iter()
            .enumerate()
            .find(|(_, s)| s.id == id)
            .ok_or_else(|| {
                let noms: Vec<&str> = b.sections.iter().map(|s| s.id.as_str()).collect();
                format!("section inconnue « {id} » (connues : {})", noms.join(", "))
            })?;
        let debut = nombre(params, "debut")?.unwrap_or(0.0).max(0.0) as usize;
        let places: Vec<_> = s
            .familles
            .iter()
            .enumerate()
            .flat_map(|(j, f)| (0..f.objets.len()).map(move |k| (i, j, k)))
            .collect();
        let v: Vec<Value> = places
            .iter()
            .skip(debut)
            .take(LISTE_MAX)
            .filter_map(|p| objet_json(b, *p, fiches))
            .collect();
        return Ok(json!({ "section": id, "total": places.len(), "debut": debut, "objets": v }));
    }
    let sections: Vec<Value> = b
        .sections
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "nom": s.nom,
                "familles": s.familles.iter().map(|f| json!({ "nom": f.nom, "objets": f.objets.len() })).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({
        "total": b.nombre(),
        "sections": sections,
        "aide": "recherche (mots) ou section (identifiant, debut) pour lister les objets ; commande poser_objet {modele: id} pour poser",
    }))
}

/// `mcf.lister` : éléments de la carte en JSON compact (au plus `LISTE_MAX` par catégorie). Paramètre facultatif
/// `quoi` : `troncons`, `quartiers`, `batiments`, `lignes`, `decor` (tout cela par défaut), ou `bibliotheque`
/// (voir [`lister_bibliotheque`]), `fiches` (bâtiments modélisés du catalogue). `decor` accepte `autour` [x, z] et
/// `rayon_m` (objets les plus proches d'abord).
fn lister(
    params: &Value,
    projet: &mut Projet,
    biblio: &super::bibliotheque::Catalogue,
    fiches: &super::modeles::Catalogue,
) -> Result<Value, String> {
    let quoi = params.get("quoi").and_then(Value::as_str);
    match quoi {
        Some("bibliotheque") => return lister_bibliotheque(params, biblio, fiches),
        Some("fiches") => {
            let v: Vec<Value> = fiches
                .fiches
                .iter()
                .map(|f| {
                    json!({ "id": f.id, "nom": f.nom, "famille": f.famille, "largeur_m": f.largeur_m,
                            "profondeur_m": f.profondeur_m, "hauteur_m": f.hauteur_m })
                })
                .collect();
            return Ok(json!({ "fiches": v }));
        }
        _ => {}
    }
    let veut = |q: &str| quoi.is_none_or(|x| x == q);
    let c = &projet.carte;
    let mut r = serde_json::Map::new();
    if veut("troncons") {
        let v: Vec<Value> = c
            .reseau
            .troncons
            .iter()
            .take(LISTE_MAX)
            .map(|(id, t)| {
                let pts = c.reseau.controle(t).map(|x| x.0).unwrap_or_default();
                json!({
                    "id": id.to_string(),
                    "classe": t.classe,
                    "nom": t.nom,
                    "de": pts.first().map(|p| p2(*p)),
                    "vers": pts.last().map(|p| p2(*p)),
                    "points": t.points.len(),
                    "verrou": t.verrou,
                })
            })
            .collect();
        r.insert(
            "troncons".into(),
            json!({ "total": c.reseau.troncons.len(), "liste": v }),
        );
    }
    if veut("quartiers") {
        let mut v: Vec<Value> = c
            .quartiers
            .affectations
            .iter()
            .map(|(id, a)| json!({ "id": id.to_string(), "type": "ilot", "repere": p2(a.repere), "famille": a.famille, "densite": a.densite }))
            .collect();
        v.extend(c.quartiers.zones.iter().map(|(id, z)| {
            json!({ "id": id.to_string(), "type": "zone_libre", "sommets": z.polygone.len(), "famille": z.famille, "densite": z.densite })
        }));
        v.truncate(LISTE_MAX);
        r.insert("quartiers".into(), json!(v));
    }
    let page = Page::lire(params)?;
    if veut("batiments") {
        let (v, trouves) = page.appliquer(c.batiments.iter().map(|(id, b)| (b.centre(), (id, b))));
        let v: Vec<Value> = v
            .into_iter()
            .map(|(id, b)| {
                json!({
                    "id": id.to_string(),
                    "centre": p2(b.centre()),
                    "niveaux": b.niveaux,
                    "famille": b.famille,
                    "modele": b.modele.as_ref().map(|m| m.fiche.clone()),
                })
            })
            .collect();
        r.insert(
            "batiments".into(),
            json!({ "total": c.batiments.len(), "trouves": trouves, "debut": page.debut, "liste": v }),
        );
    }
    if veut("lignes") {
        let v: Vec<Value> = c
            .reseau
            .lignes_electriques
            .iter()
            .take(LISTE_MAX)
            .map(|(id, l)| json!({ "id": id.to_string(), "points": l.points.len() }))
            .collect();
        r.insert("lignes_electriques".into(), json!(v));
    }
    if veut("decor") {
        let (v, trouves) = page.appliquer(c.decor.iter().map(|(id, o)| (o.position, (id, o))));
        let liste: Vec<Value> = v
            .into_iter()
            .map(|(id, o)| {
                json!({
                    "id": id.to_string(),
                    "modele": o.modele,
                    "position": p2(o.position),
                    "cap_deg": arrondi(o.cap_deg),
                    "echelle": o.echelle,
                    "dy_m": arrondi(o.decalage_y_m),
                    "tangage_deg": arrondi(o.tangage_deg),
                    "roulis_deg": arrondi(o.roulis_deg),
                    "verrou": o.verrou,
                })
            })
            .collect();
        r.insert(
            "decor".into(),
            json!({ "total": c.decor.len(), "trouves": trouves, "debut": page.debut, "liste": liste }),
        );
    }
    if r.is_empty() {
        return Err(
            "« quoi » : troncons, quartiers, batiments, lignes, decor, bibliotheque ou fiches".into(),
        );
    }
    Ok(Value::Object(r))
}

/// Poses au plus par appel de `poser_objets` (une composition de mobilier, pas un remplissage de quartier).
const LOT_MAX: usize = 500;

/// Une pose validée, prête à écrire.
enum Pose {
    Batiment(mcf_carte::Batiment),
    Objet(mcf_carte::ObjetDecor),
}

/// Prépare une pose {modele, position, cap_deg?, echelle?, dy_m?, tangage_deg?, roulis_deg?} : objet connu de la
/// bibliothèque (jamais un chemin), bâtiment modélisé s'il a une fiche, bornes de `ObjetDecor` / `Batiment`.
fn preparer_pose(
    v: &Value,
    b: &mcf_carte::Bibliotheque,
    catalogue: &super::modeles::Catalogue,
    m: &mcf_carte::Manifeste,
) -> Result<Pose, String> {
    let modele = v
        .get("modele")
        .and_then(Value::as_str)
        .ok_or("« modele » manquant (identifiant d'objet de la bibliothèque)")?;
    let o = b.chercher_id(modele).ok_or_else(|| {
        format!("objet inconnu « {modele} » : lister {{quoi: \"bibliotheque\", recherche: …}}")
    })?;
    let position = point(v, "position")?;
    let cap = nombre(v, "cap_deg")?.unwrap_or(0.0);
    if let Some(f) = super::bibliotheque::fiche_de(o, catalogue).and_then(|i| catalogue.fiches.get(i)) {
        let mut bat = f.batiment(position, cap);
        bat.fondation = super::fondations::DEFAUT;
        bat.decalage_y_m = nombre(v, "dy_m")?.unwrap_or(0.0);
        bat.valider(m)?;
        return Ok(Pose::Batiment(bat));
    }
    let mut d = mcf_carte::ObjetDecor::nouveau(&o.id, position, cap);
    d.echelle = nombre(v, "echelle")?.unwrap_or(1.0);
    d.decalage_y_m = nombre(v, "dy_m")?.unwrap_or(0.0);
    d.tangage_deg = nombre(v, "tangage_deg")?.unwrap_or(0.0);
    d.roulis_deg = nombre(v, "roulis_deg")?.unwrap_or(0.0);
    d.valider(m)?;
    Ok(Pose::Objet(d))
}

/// `mcf.commande` : une action de l'interface, une étape d'historique annulable. Paramètre `action` :
/// - `tracer_route` {classe, points, accroche_m?} ; `ligne_electrique` {points} ;
/// - `affecter` {point, famille, densite} ; `zone_libre` {points, famille, densite} ;
/// - `lotir` {point} ou {tout: true} ; `poser_modele` {fiche, centre, cap_deg?} (fiches : maison_a, superette ; une fiche inconnue liste les autres) ;
/// - `transformer` {batiments, cap_deg?, deplacement? [dx, dz], dy_m?} (autour du centre de la sélection) ;
/// - `relief` {pinceau: lever|abaisser|lisser|aplanir|naturel, centre, rayon_m, force, cible_m?} ;
/// - `sol` {surface, centre, rayon_m, durete?, force?} : un coup de pinceau de peinture du sol ; `sol_zone`
///   {surface, points, fondu_m?} : remplit un contour (place, quai). `surface` : bitume, gravier, dalles, paves,
///   beton, terre, sable, quai ou gomme ;
/// - `poser_objet` {modele, position, cap_deg?, echelle?, dy_m?, tangage_deg?, roulis_deg?} : n'importe quel objet
///   de la bibliothèque (identifiant de `lister` {quoi: "bibliotheque"}) ; un bâtiment modélisé se pose avec son
///   empreinte, comme dans l'interface ; `poser_objets` {objets: [poses]} : un lot de `LOT_MAX` au plus, tout
///   validé avant d'écrire, une seule étape d'historique ;
/// - `transformer_objets` {objets, deplacement?, cap_deg?, dy_m?, tangage_deg?, roulis_deg?, echelle?} : chaque
///   objet tourne sur lui-même ; `echelle` est absolue, le reste s'ajoute ;
/// - `supprimer` {batiments?, objets?} (les éléments verrouillés restent) ;
/// - `verrouiller_route` {troncon, verrou} ; `selectionner_route` {troncon} ;
/// - `selectionner_batiments` {batiments} : sélection de l'éditeur (inspecteur), carte non modifiée ; `LISTE_MAX`
///   identifiants au plus, ceux qui n'existent pas sont écartés, liste vide = rien de sélectionné ;
/// - `nature` {biome, centre, rayon_m, force?} : un coup de pinceau de l'onglet Nature (biome des palettes de
///   l'éditeur, ou `gomme` : tous les biomes) ; `neige` {altitude_debut_m?, fondu_m?, pente_max?, retirer?} : neige
///   d'altitude de la carte ; `etape` {nom} : étape affichée (rien n'est écrit dans la carte) ;
/// - `nommer` {troncon, nom} ; `annuler` ; `refaire` ; `enregistrer` (dossier du projet déjà ouvert seulement) ;
/// - `piloter` {position?, cap_deg?} : hélicoptère de test (comme Maj + V), rien n'est écrit dans la carte ;
///   `quitter_conduite` : fin de la conduite ou du pilotage.
fn commande(
    params: &Value,
    projet: &mut Projet,
    edition: &mut Edition,
    catalogue: &super::modeles::Catalogue,
    biblio: &super::bibliotheque::Catalogue,
) -> Result<Value, String> {
    use mcf_carte::{Densite, Famille, relief::Pinceau};
    use mcf_geo::ClasseRoute;
    let action = params
        .get("action")
        .and_then(Value::as_str)
        .ok_or("« action » manquante")?;
    let ids = |v: &[Id]| v.iter().map(Id::to_string).collect::<Vec<_>>();
    match action {
        "verrouiller_route" | "selectionner_route" => {
            let id = params
                .get("troncon")
                .and_then(Value::as_str)
                .and_then(|s| Id::try_from(s.to_owned()).ok())
                .ok_or("Identifiant de tronçon attendu")?;
            if !projet.carte.reseau.troncons.contains_key(&id) {
                return Err("Route introuvable".into());
            }
            if action == "verrouiller_route" {
                let verrou = params
                    .get("verrou")
                    .and_then(Value::as_bool)
                    .ok_or("Booléen verrou attendu")?;
                projet.carte.modifier("Verrouiller la route", |tx| {
                    tx.reseau()
                        .troncons
                        .get_mut(&id)
                        .ok_or("Route introuvable")?
                        .verrou = verrou;
                    Ok(())
                })?;
            } else {
                edition.selection = Selection::Troncon(id);
            }
            Ok(json!({"message": "Route mise à jour", "troncon": id.to_string()}))
        }
        "selectionner_batiments" => {
            let mut vus = std::collections::BTreeSet::new();
            let choisis: Vec<Id> = tableau(params, "batiments")
                .ok_or("« batiments » : liste d'identifiants")?
                .iter()
                .take(LISTE_MAX)
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .and_then(|s| Id::try_from(s).ok())
                        .ok_or_else(|| format!("identifiant invalide {v}"))
                })
                .collect::<Result<Vec<Id>, String>>()?
                .into_iter()
                .filter(|id| projet.carte.batiments.contains_key(id) && vus.insert(*id))
                .collect();
            let n = choisis.len();
            edition.selection = if choisis.is_empty() {
                Selection::Rien
            } else {
                Selection::Batiments(choisis.clone())
            };
            Ok(json!({
                "message": format!("{n} bâtiment(s) sélectionné(s)"),
                "batiments": ids(&choisis),
            }))
        }
        "tracer_route" => {
            let classe: ClasseRoute = enumeration(params, "classe", &ClasseRoute::TOUTES)?;
            let pts = points(params, "points")?;
            let accroche = nombre(params, "accroche_m")?
                .unwrap_or(mcf_carte::carte_de_test::ACCROCHE_M)
                .clamp(0.0, 20.0);
            let crees = projet.carte.tracer_route(classe, &pts, accroche)?;
            Ok(
                json!({ "message": format!("{} tracée ({} tronçon(s))", classe.nom(), crees.len()), "troncons": ids(&crees) }),
            )
        }
        "ligne_electrique" => {
            let pts = points(params, "points")?;
            let id = projet.carte.modifier("Ligne électrique", |tx| {
                let (r, m) = tx.reseau_et_manifeste();
                r.tracer_ligne_electrique(&pts, m)
            })?;
            Ok(json!({ "message": "ligne électrique tracée", "id": id.to_string() }))
        }
        "affecter" => {
            let p = point(params, "point")?;
            let f: Famille = enumeration(params, "famille", &Famille::TOUTES)?;
            let d: Densite = enumeration(params, "densite", &Densite::TOUTES)?;
            let id = projet.carte.affecter(p, f, d)?;
            Ok(json!({ "message": format!("îlot affecté : {} {}", f.nom(), d.nom()), "id": id.to_string() }))
        }
        "zone_libre" => {
            let pts = points(params, "points")?;
            if pts.len() < 3 || !mcf_geo::polygone::est_simple(&pts) {
                return Err("zone : au moins 3 sommets, bords qui ne se croisent pas".into());
            }
            let f: Famille = enumeration(params, "famille", &Famille::TOUTES)?;
            let d: Densite = enumeration(params, "densite", &Densite::TOUTES)?;
            let id = projet.carte.ajouter_zone(pts, f, d)?;
            Ok(json!({ "message": "zone libre ajoutée", "id": id.to_string() }))
        }
        "lotir" => {
            let n = if params.get("tout").and_then(Value::as_bool) == Some(true) {
                projet.carte.lotir_tout()?
            } else {
                let p = point(params, "point")?;
                let id =
                    super::outils::quartier_en(&mut projet.carte, p).ok_or("aucun quartier à ce point")?;
                projet.carte.lotir(id)?
            };
            Ok(json!({ "message": format!("{n} bâtiment(s) ont poussé"), "batiments": n }))
        }
        "poser_modele" => {
            let nom = params
                .get("fiche")
                .and_then(Value::as_str)
                .ok_or("« fiche » manquante")?;
            let fiche = catalogue.fiche(nom).ok_or_else(|| {
                let noms: Vec<&str> = catalogue.fiches.iter().map(|f| f.id.as_str()).collect();
                format!("fiche inconnue « {nom} » (connues : {})", noms.join(", "))
            })?;
            let centre = point(params, "centre")?;
            let cap = nombre(params, "cap_deg")?.unwrap_or(0.0);
            let id = projet
                .carte
                .poser_modele(fiche, centre, cap, super::fondations::DEFAUT)?;
            Ok(json!({ "message": format!("« {} » posé", fiche.nom), "id": id.to_string() }))
        }
        "poser_objet" | "poser_objets" => {
            let liste: Vec<Value> = if action == "poser_objet" {
                vec![params.clone()]
            } else {
                tableau(params, "objets").ok_or("« objets » : liste de poses {modele, position, …}")?
            };
            if liste.is_empty() || liste.len() > LOT_MAX {
                return Err(format!("« objets » : 1 à {LOT_MAX} poses par appel"));
            }
            let b = biblio.biblio.as_ref().ok_or("bibliothèque absente")?;
            // Tout est préparé et validé avant d'écrire : une pose refusée n'en laisse aucune.
            let poses = liste
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    preparer_pose(v, b, catalogue, &projet.carte.manifeste)
                        .map_err(|e| format!("pose {i} : {e}"))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let libelle = if poses.len() == 1 {
                "Poser un objet".to_owned()
            } else {
                format!("Poser {} objets", poses.len())
            };
            let crees = projet.carte.modifier(&libelle, |tx| {
                let mut v = Vec::new();
                for p in &poses {
                    let id = Id::nouveau();
                    match p {
                        Pose::Batiment(b) => tx.poser_batiment(id, b.clone()),
                        Pose::Objet(o) => tx.poser_objet(id, o.clone()),
                    }
                    v.push(json!({ "id": id.to_string(), "type": match p { Pose::Batiment(_) => "batiment", Pose::Objet(_) => "objet" } }));
                }
                Ok::<_, String>(v)
            })?;
            let n = crees.len();
            if action == "poser_objet" {
                let mut r = crees.into_iter().next().unwrap_or(Value::Null);
                r["message"] = json!("objet posé");
                Ok(r)
            } else {
                Ok(
                    json!({ "message": format!("{n} objet(s) posé(s), une seule annulation"), "poses": crees }),
                )
            }
        }
        "transformer_objets" => {
            let ids = identifiants(params, "objets")?;
            if ids.is_empty() {
                return Err("« objets » : liste d'identifiants (lister {quoi: \"decor\"})".into());
            }
            let delta = match params.get("deplacement") {
                Some(_) => point(params, "deplacement")?,
                None => [0.0, 0.0],
            };
            let t = mcf_carte::Transformation {
                delta,
                dy_m: nombre(params, "dy_m")?.unwrap_or(0.0),
                cap_deg: nombre(params, "cap_deg")?.unwrap_or(0.0),
                tangage_deg: nombre(params, "tangage_deg")?.unwrap_or(0.0),
                roulis_deg: nombre(params, "roulis_deg")?.unwrap_or(0.0),
                ..Default::default()
            };
            let echelle = nombre(params, "echelle")?
                .map(|e| e.clamp(mcf_carte::decor::ECHELLE.0, mcf_carte::decor::ECHELLE.1));
            let m = projet.carte.manifeste.clone();
            let n = projet.carte.modifier("Transformer des objets", |tx| {
                let mut n = 0;
                for id in &ids {
                    if let Some(o) = tx.objet(*id)
                        && !o.verrou
                    {
                        let mut v = o.clone();
                        v.transformer(&mcf_carte::Transformation {
                            pivot: v.position,
                            ..t
                        });
                        if let Some(e) = echelle {
                            v.echelle = e;
                        }
                        v.valider(&m)?;
                        *o = v;
                        n += 1;
                    }
                }
                Ok::<_, String>(n)
            })?;
            Ok(json!({ "message": format!("{n} objet(s) transformé(s)") }))
        }
        "supprimer" => {
            let (bats, objs) = (
                identifiants(params, "batiments")?,
                identifiants(params, "objets")?,
            );
            if bats.is_empty() && objs.is_empty() {
                return Err("« batiments » et / ou « objets » : listes d'identifiants".into());
            }
            let (nb, no) = projet.carte.modifier("Supprimer (IA)", |tx| {
                let (mut nb, mut no) = (0, 0);
                for id in &bats {
                    if tx.carte().batiments.get(id).is_some_and(|b| !b.verrou) {
                        tx.retirer_batiment(*id);
                        nb += 1;
                    }
                }
                for id in &objs {
                    if tx.carte().decor.get(id).is_some_and(|o| !o.verrou) {
                        tx.retirer_objet(*id);
                        no += 1;
                    }
                }
                Ok::<_, String>((nb, no))
            })?;
            Ok(json!({ "message": format!("{nb} bâtiment(s) et {no} objet(s) supprimé(s)") }))
        }
        "transformer" => {
            let ids: Vec<Id> = tableau(params, "batiments")
                .ok_or("« batiments » : liste d'identifiants")?
                .iter()
                .take(LISTE_MAX)
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .and_then(|s| Id::try_from(s).ok())
                        .ok_or_else(|| format!("identifiant invalide {v}"))
                })
                .collect::<Result<_, String>>()?;
            let pivot = super::gizmo::pivot(projet, &ids).ok_or("aucun de ces bâtiments n'existe")?;
            let delta = match params.get("deplacement") {
                Some(_) => point(params, "deplacement")?,
                None => [0.0, 0.0],
            };
            let t = mcf_carte::Transformation {
                delta,
                dy_m: nombre(params, "dy_m")?.unwrap_or(0.0),
                cap_deg: nombre(params, "cap_deg")?.unwrap_or(0.0),
                pivot,
                ..Default::default()
            };
            let n = projet.carte.transformer_batiments(&ids, &t)?;
            Ok(json!({ "message": format!("{n} bâtiment(s) transformé(s)") }))
        }
        "relief" => {
            let pinceau = match params.get("pinceau").and_then(Value::as_str) {
                Some("lever") => Pinceau::Lever,
                Some("abaisser") => Pinceau::Abaisser,
                Some("lisser") => Pinceau::Lisser,
                Some("aplanir") => Pinceau::Aplanir,
                Some("naturel") => Pinceau::Naturel,
                _ => return Err("« pinceau » : lever, abaisser, lisser, aplanir ou naturel".into()),
            };
            let centre = point(params, "centre")?;
            if !projet.carte.manifeste.contient(centre) {
                return Err("« centre » hors de la carte".into());
            }
            let rayon = nombre(params, "rayon_m")?
                .ok_or("« rayon_m » manquant")?
                .clamp(2.0, 2000.0);
            // Lever / abaisser / naturel : mètres au centre ; lisser / aplanir : part du chemin (0 à 1).
            let force = nombre(params, "force")?.ok_or("« force » manquante")?;
            let force = match pinceau {
                Pinceau::Lisser | Pinceau::Aplanir => force.clamp(0.0, 1.0),
                _ => force.clamp(0.0, 100.0),
            };
            let cible = nombre(params, "cible_m")?.unwrap_or(edition.cible);
            projet.carte.pinceau(pinceau, centre, rayon, force, cible);
            // Un appel = un trait = une annulation.
            projet.carte.fin_trait();
            Ok(json!({ "message": "relief modifié" }))
        }
        "sol" | "sol_zone" => {
            use mcf_carte::peinture::Surface;
            let cle = params
                .get("surface")
                .and_then(Value::as_str)
                .ok_or("« surface » manquante")?;
            let surface = match cle {
                "gomme" => None,
                c => Some(Surface::depuis_cle(c).ok_or_else(|| {
                    let toutes: Vec<&str> = Surface::TOUTES.iter().map(|s| s.cle()).collect();
                    format!("« surface » : {} ou gomme", toutes.join(", "))
                })?),
            };
            let nom = surface.map_or("gomme", Surface::nom);
            if action == "sol_zone" {
                let zone = points(params, "points")?;
                let fondu = nombre(params, "fondu_m")?.unwrap_or(0.5);
                projet.carte.peindre_zone(surface, &zone, fondu)?;
                return Ok(json!({ "message": format!("zone de sol peinte : {nom}") }));
            }
            let centre = point(params, "centre")?;
            if !projet.carte.manifeste.contient(centre) {
                return Err("« centre » hors de la carte".into());
            }
            let rayon = nombre(params, "rayon_m")?.ok_or("« rayon_m » manquant")?;
            let durete = nombre(params, "durete")?.unwrap_or(0.6);
            let force = nombre(params, "force")?.unwrap_or(1.0);
            let complet = projet.carte.peindre_sol(surface, centre, rayon, durete, force);
            // Un appel = un trait = une annulation.
            projet.carte.fin_trait();
            if !complet {
                return Err(format!(
                    "sol peint en partie : plafond de {} blocs atteint",
                    mcf_carte::peinture::MAX_BLOCS
                ));
            }
            Ok(json!({ "message": format!("sol peint : {nom}") }))
        }
        "nature" => {
            // Biome des palettes de l'éditeur (relues ici : commande rare) ou gomme de tous les biomes.
            let cle = params
                .get("biome")
                .and_then(Value::as_str)
                .ok_or("« biome » manquant")?;
            let palettes = mcf_carte::io::lire_palettes(
                &super::bibliotheque::racine_assets()
                    .join("nature")
                    .join("biomes.json"),
            )?;
            let biome = match cle {
                "gomme" => None,
                c => Some((
                    c,
                    palettes.biomes.get(c).ok_or_else(|| {
                        let tous: Vec<&str> = palettes.biomes.keys().map(String::as_str).collect();
                        format!("« biome » : {} ou gomme", tous.join(", "))
                    })?,
                )),
            };
            let centre = point(params, "centre")?;
            if !projet.carte.manifeste.contient(centre) {
                return Err("« centre » hors de la carte".into());
            }
            let rayon = nombre(params, "rayon_m")?.ok_or("« rayon_m » manquant")?;
            let force = nombre(params, "force")?.unwrap_or(1.0);
            let r = projet.carte.peindre_nature(biome, centre, rayon, force);
            // Un appel = un trait = une annulation.
            projet.carte.fin_trait();
            r?;
            Ok(json!({ "message": format!("nature peinte : {cle}") }))
        }
        "neige" => {
            let mut v = projet.carte.vegetation.clone();
            v.neige = if params.get("retirer").and_then(Value::as_bool) == Some(true) {
                None
            } else {
                let d = mcf_vegetation::NeigeAltitude::default();
                let n = mcf_vegetation::NeigeAltitude {
                    altitude_debut_m: nombre(params, "altitude_debut_m")?
                        .map_or(d.altitude_debut_m, |x| x as f32),
                    fondu_m: nombre(params, "fondu_m")?.map_or(d.fondu_m, |x| x as f32),
                    pente_max: nombre(params, "pente_max")?.map_or(d.pente_max, |x| x as f32),
                };
                n.valider().map_err(|e| format!("neige : {e}"))?;
                Some(n)
            };
            projet.carte.remplacer_vegetation(v)?;
            Ok(json!({ "message": "neige d'altitude réglée" }))
        }
        "etape" => {
            let nom = params
                .get("nom")
                .and_then(Value::as_str)
                .ok_or("« nom » manquant")?;
            let e = super::Etape::TOUTES
                .into_iter()
                .find(|e| e.nom().eq_ignore_ascii_case(nom))
                .ok_or("« nom » : nom d'une étape (Cadre, Relief, Eau, Réseau, Sol, Nature, Quartiers, Bâti, Exporter)")?;
            edition.aller_a(e);
            Ok(json!({ "message": format!("étape : {}", e.nom()) }))
        }
        "nommer" => {
            let id: Id = params
                .get("troncon")
                .and_then(Value::as_str)
                .ok_or("« troncon » manquant")?
                .to_owned()
                .try_into()
                .map_err(|_| "identifiant de tronçon invalide".to_string())?;
            let nom = params
                .get("nom")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|n| !n.is_empty());
            projet.carte.modifier("Nommer la voie", |tx| {
                let t = tx.reseau().troncons.get_mut(&id).ok_or("tronçon introuvable")?;
                t.nom = nom.map(str::to_owned);
                Ok::<_, String>(())
            })?;
            Ok(json!({ "message": "voie nommée" }))
        }
        "piloter" => {
            if edition.conduite {
                return Err("conduite ou pilotage déjà en cours".into());
            }
            if let Some(p) = params.get("position") {
                let p: [f64; 2] = serde_json::from_value(p.clone()).map_err(|e| format!("position : {e}"))?;
                if !p.iter().all(|v| v.is_finite()) {
                    return Err("position non finie".into());
                }
                let cap = nombre(params, "cap_deg")?.unwrap_or(0.0);
                edition.depart = Some(super::depart::Depart {
                    position: p,
                    cap: cap.to_radians() as f32,
                });
            }
            edition.vol = true;
            edition.conduite = true;
            Ok(json!({ "message": "pilotage demandé (voir etat : edition.conduite, edition.vol)" }))
        }
        "quitter_conduite" => {
            edition.conduite = false;
            Ok(json!({ "message": "conduite ou pilotage terminé" }))
        }
        "annuler" => {
            let l = projet.carte.annuler().ok_or("rien à annuler")?;
            edition.points.clear();
            Ok(json!({ "message": format!("annulé : {l}") }))
        }
        "refaire" => {
            let l = projet.carte.refaire().ok_or("rien à refaire")?;
            Ok(json!({ "message": format!("refait : {l}") }))
        }
        "enregistrer" => {
            if projet.carte.dossier.is_none() {
                return Err("aucun dossier de projet ouvert : enregistrer d'abord depuis l'interface".into());
            }
            projet.carte.enregistrer(None)?;
            Ok(json!({ "message": "projet enregistré" }))
        }
        a => Err(format!(
            "action inconnue « {a} » (tracer_route, ligne_electrique, affecter, zone_libre, lotir, poser_modele, \
             poser_objet, poser_objets, transformer, transformer_objets, supprimer, relief, nommer, annuler, refaire, enregistrer)"
        )),
    }
}

/// Vue capturée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VueCapture {
    Plan,
    Perspective,
    Fenetre,
}

/// Rectangle à découper (pixels physiques), côté maximal de l'image rendue.
fn preparer_capture(
    params: &Value,
    zone: &ZoneVues,
    edition: &Edition,
    echelle: f32,
) -> Result<(Option<URect>, u32, VueCapture), String> {
    let vue = match params.get("vue").and_then(Value::as_str).unwrap_or("3d") {
        "plan" => VueCapture::Plan,
        "3d" | "perspective" => VueCapture::Perspective,
        "fenetre" => VueCapture::Fenetre,
        v => return Err(format!("« vue » : plan, 3d ou fenetre (reçu « {v} »)")),
    };
    let cote = match nombre(params, "taille_max")? {
        None => CAPTURE_DEFAUT_PX,
        Some(t) => (t as u32).clamp(64, CAPTURE_MAX_PX),
    };
    let rect = match vue {
        VueCapture::Fenetre => None,
        VueCapture::Plan | VueCapture::Perspective => {
            let v = if vue == VueCapture::Plan {
                Vue::Plan
            } else {
                Vue::Perspective
            };
            let r = rect_de(v, zone.rect, edition.disposition).ok_or_else(|| {
                format!(
                    "la vue demandée n'est pas affichée (disposition « {} ») : changer la disposition avec mcf.camera",
                    nom_disposition(edition.disposition)
                )
            })?;
            let min = (r.min * echelle).max(Vec2::ZERO).as_uvec2();
            let max = (r.max * echelle).max(Vec2::ZERO).as_uvec2();
            Some(URect::from_corners(min, max))
        }
    };
    Ok((rect, cote, vue))
}

/// Découpe, réduit (moyenne par blocs) et encode en PNG (RVB, sans alpha).
fn encoder_capture(image: &Image, rect: Option<URect>, cote: u32, vue: VueCapture) -> Result<Value, String> {
    use bevy::render::render_resource::TextureFormat;
    let (w, h) = (image.width(), image.height());
    let donnees = image.data.as_deref().ok_or("capture vide")?;
    if donnees.len() != (w as usize) * (h as usize) * 4 {
        return Err(format!(
            "capture de taille inattendue ({} octets pour {w} × {h})",
            donnees.len()
        ));
    }
    let bgra = match image.texture_descriptor.format {
        TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => true,
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => false,
        f => return Err(format!("format de capture non pris en charge : {f:?}")),
    };
    let r = rect
        .unwrap_or(URect::new(0, 0, w, h))
        .intersect(URect::new(0, 0, w, h));
    let (rw, rh) = (r.width(), r.height());
    if rw == 0 || rh == 0 {
        return Err("zone de capture vide".into());
    }
    let (sw, sh, rgb) = reduire(donnees, w, r, cote, bgra);
    let png = encoder_png(&rgb, sw, sh)?;
    Ok(json!({
        "vue": match vue { VueCapture::Plan => "plan", VueCapture::Perspective => "3d", VueCapture::Fenetre => "fenetre" },
        "largeur": sw,
        "hauteur": sh,
        "source": [rw, rh],
        "png_base64": base64(&png),
    }))
}

/// Réduction par moyenne de blocs (facteur réel, chaque pixel de sortie moyenne sa zone source).
fn reduire(donnees: &[u8], largeur: u32, r: URect, cote: u32, bgra: bool) -> (u32, u32, Vec<u8>) {
    let (rw, rh) = (r.width(), r.height());
    let f = (rw.max(rh) as f32 / cote as f32).max(1.0);
    let sw = ((rw as f32 / f).round() as u32).max(1);
    let sh = ((rh as f32 / f).round() as u32).max(1);
    let mut sortie = Vec::with_capacity((sw * sh * 3) as usize);
    for y in 0..sh {
        let y0 = r.min.y + y * rh / sh;
        let y1 = (r.min.y + (y + 1) * rh / sh).max(y0 + 1);
        for x in 0..sw {
            let x0 = r.min.x + x * rw / sw;
            let x1 = (r.min.x + (x + 1) * rw / sw).max(x0 + 1);
            let mut s = [0u32; 3];
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let i = ((yy * largeur + xx) * 4) as usize;
                    let p = &donnees[i..i + 3];
                    let (rr, g, b) = if bgra {
                        (p[2], p[1], p[0])
                    } else {
                        (p[0], p[1], p[2])
                    };
                    s[0] += u32::from(rr);
                    s[1] += u32::from(g);
                    s[2] += u32::from(b);
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            sortie.extend(s.map(|c| ((c + n / 2) / n) as u8));
        }
    }
    (sw, sh, sortie)
}

fn encoder_png(rgb: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut sortie = Vec::new();
    let mut e = png::Encoder::new(&mut sortie, w, h);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    let mut ecrivain = e.write_header().map_err(|e| e.to_string())?;
    ecrivain.write_image_data(rgb).map_err(|e| e.to_string())?;
    ecrivain.finish().map_err(|e| e.to_string())?;
    Ok(sortie)
}

/// Base64 standard (RFC 4648, avec remplissage).
fn base64(octets: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(octets.len().div_ceil(3) * 4);
    for bloc in octets.chunks(3) {
        let n = (u32::from(bloc[0]) << 16)
            | (u32::from(*bloc.get(1).unwrap_or(&0)) << 8)
            | u32::from(*bloc.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= bloc.len() {
                s.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_conforme_a_la_rfc() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn comparaison_du_jeton() {
        assert!(egal_temps_constant(b"abc", b"abc"));
        assert!(!egal_temps_constant(b"abc", b"abd"));
        assert!(!egal_temps_constant(b"abc", b"abcd"));
    }

    fn canal() -> (mpsc::Sender<Requete>, mpsc::Receiver<Requete>) {
        mpsc::channel()
    }

    #[test]
    fn requetes_refusees_avant_le_monde() {
        let (tx, rx) = canal();
        let j = "a".repeat(64);
        // Une requête HTTP (page web) n'est pas du JSON.
        let r = traiter("POST / HTTP/1.1", &j, &tx);
        assert!(
            r["erreur"].as_str().is_some_and(|e| e.contains("illisible")),
            "{r}"
        );
        // Mauvais jeton, jeton absent.
        let r = traiter(r#"{"id":1,"jeton":"b","methode":"mcf.etat"}"#, &j, &tx);
        assert_eq!(r["erreur"], "jeton refusé");
        let r = traiter(r#"{"id":2,"methode":"mcf.etat"}"#, &j, &tx);
        assert_eq!(r["erreur"], "jeton refusé");
        // Méthode hors liste (écriture brute de bevy_remote par exemple).
        let r = traiter(
            &format!(r#"{{"id":3,"jeton":"{j}","methode":"world.insert_components"}}"#),
            &j,
            &tx,
        );
        assert!(
            r["erreur"].as_str().is_some_and(|e| e.contains("inconnue")),
            "{r}"
        );
        assert_eq!(r["id"], 3);
        // Rien n'a atteint le monde Bevy.
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn requete_valide_transmise_et_reponse_relayee() {
        let (tx, rx) = canal();
        let j = "c".repeat(64);
        let fil = std::thread::spawn(move || {
            let r = rx.recv().expect("requête transmise");
            assert_eq!(r.methode, "mcf.etat");
            r.reponse.send(Ok(json!({"ok": true}))).expect("réponse");
        });
        let r = traiter(
            &format!(r#"{{"id":7,"jeton":"{j}","methode":"mcf.etat"}}"#),
            &j,
            &tx,
        );
        fil.join().expect("fil");
        assert_eq!(r, json!({"id": 7, "resultat": {"ok": true}}));
    }

    fn projet(carte: &mcf_carte::Carte) -> Projet {
        Projet {
            carte: carte.clone(),
            message: String::new(),
            erreur: false,
            nouvelles: Vec::new(),
        }
    }

    /// Positions des nœuds et nombre de tronçons : la forme du réseau, sans les identifiants (tirés au hasard).
    fn forme(p: &Projet) -> (Vec<[i64; 2]>, usize, usize, usize) {
        let mut n: Vec<[i64; 2]> = p
            .carte
            .reseau
            .noeuds
            .values()
            .map(|x| {
                [
                    (x.position[0] * 100.0).round() as i64,
                    (x.position[1] * 100.0).round() as i64,
                ]
            })
            .collect();
        n.sort_unstable();
        (
            n,
            p.carte.reseau.troncons.len(),
            p.carte.quartiers.affectations.len(),
            p.carte.batiments.len(),
        )
    }

    /// `selectionner_batiments` : sélection de l'inspecteur sans souris (essai à l'écran du choix « Forme »).
    /// Ids inconnus et doublons écartés, liste vide = rien, carte non modifiée (aucune étape d'historique),
    /// identifiant mal formé refusé.
    #[test]
    fn selectionner_batiments_par_id_sans_toucher_la_carte() {
        let catalogue = super::super::modeles::Catalogue::default();
        let biblio = super::super::bibliotheque::Catalogue::default();
        let base = mcf_carte::Carte::nouvelle(mcf_carte::Manifeste::nouveau("t", 512.0)).expect("carte");
        let mut ia = projet(&base);
        let mut edition = Edition::default();
        let b = mcf_carte::Batiment {
            empreinte: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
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
        let (a, c) = (Id(7), Id(9));
        ia.carte
            .modifier("Deux bâtiments", |tx| {
                tx.poser_batiment(a, b.clone());
                tx.poser_batiment(c, b.clone());
                Ok(())
            })
            .expect("poser");
        let revision = ia.carte.revisions;
        let (avant, _) = ia.carte.historique();
        let avant = avant.len();
        let v = json!({ "action": "selectionner_batiments", "batiments": [c.to_string(), "00000000000000ff", c.to_string(), a.to_string()] });
        let r = commande(&v, &mut ia, &mut edition, &catalogue, &biblio).expect("sélection");
        assert_eq!(edition.selection, Selection::Batiments(vec![c, a]));
        assert_eq!(r["batiments"], json!([c.to_string(), a.to_string()]));
        assert_eq!(ia.carte.revisions, revision, "carte non modifiée");
        assert_eq!(ia.carte.historique().0.len(), avant, "aucune étape");
        let v = json!({ "action": "selectionner_batiments", "batiments": ["00000000000000ff"] });
        commande(&v, &mut ia, &mut edition, &catalogue, &biblio).expect("vide");
        assert_eq!(edition.selection, Selection::Rien);
        for v in [
            json!({ "action": "selectionner_batiments", "batiments": ["pas un id"] }),
            json!({ "action": "selectionner_batiments" }),
        ] {
            assert!(
                commande(&v, &mut ia, &mut edition, &catalogue, &biblio).is_err(),
                "{v}"
            );
        }
    }

    #[test]
    fn commandes_comme_a_la_main_et_annulables() {
        let catalogue = super::super::modeles::Catalogue::default();
        let biblio = super::super::bibliotheque::Catalogue::default();
        // Même carte de départ (même graine de lotissement) pour les deux chemins.
        let base = mcf_carte::Carte::nouvelle(mcf_carte::Manifeste::nouveau("t", 512.0)).expect("carte");
        let mut ia = projet(&base);
        let mut edition = Edition::default();
        let mut main = projet(&base);
        // Un îlot fermé par quatre rues, affecté puis loti : par le MCP…
        let rues = [
            [[-100.0, -100.0], [100.0, -100.0]],
            [[100.0, -100.0], [100.0, 100.0]],
            [[100.0, 100.0], [-100.0, 100.0]],
            [[-100.0, 100.0], [-100.0, -100.0]],
        ];
        for r in rues {
            let v = json!({ "action": "tracer_route", "classe": "rue", "points": r });
            commande(&v, &mut ia, &mut edition, &catalogue, &biblio).expect("tracer");
        }
        let v =
            json!({ "action": "affecter", "point": [0, 0], "famille": "residentiel", "densite": "moyenne" });
        commande(&v, &mut ia, &mut edition, &catalogue, &biblio).expect("affecter");
        // … et à la main (mêmes fonctions que l'interface).
        for r in rues {
            main.carte
                .tracer_route(
                    mcf_geo::ClasseRoute::Rue,
                    &r,
                    mcf_carte::carte_de_test::ACCROCHE_M,
                )
                .expect("tracer");
        }
        main.carte
            .affecter(
                [0.0, 0.0],
                mcf_carte::Famille::Residentiel,
                mcf_carte::Densite::Moyenne,
            )
            .expect("affecter");
        assert_eq!(forme(&ia), forme(&main), "réseau et quartier identiques");
        // Le lotissement dépend des identifiants (tirés au hasard à chaque tracé, même à la main) : on lotit donc le
        // même état par les deux chemins.
        let mut main = projet(&ia.carte);
        let v = json!({ "action": "lotir", "point": [0, 0] });
        let lotis = commande(&v, &mut ia, &mut edition, &catalogue, &biblio).expect("lotir");
        let id = super::super::outils::quartier_en(&mut main.carte, [0.0, 0.0]).expect("quartier");
        main.carte.lotir(id).expect("lotir");
        // Identifiants neufs de part et d'autre : on compare le contenu, trié.
        let bati = |p: &Projet| {
            let mut v: Vec<String> = p.carte.batiments.values().map(|b| format!("{b:?}")).collect();
            v.sort_unstable();
            v
        };
        assert_eq!(bati(&ia), bati(&main), "même bâti qu'à la main");
        assert!(lotis["batiments"].as_u64().is_some_and(|n| n > 0), "{lotis}");
        // Annuler le lotissement par le MCP : plus aucun bâtiment, le reste intact ; refaire le rétablit.
        let avant = forme(&ia);
        commande(
            &json!({ "action": "annuler" }),
            &mut ia,
            &mut edition,
            &catalogue,
            &biblio,
        )
        .expect("annuler");
        assert_eq!(ia.carte.batiments.len(), 0);
        assert_eq!(forme(&ia).1, avant.1);
        commande(
            &json!({ "action": "refaire" }),
            &mut ia,
            &mut edition,
            &catalogue,
            &biblio,
        )
        .expect("refaire");
        assert_eq!(forme(&ia), avant);
        // Entrées refusées sans rien modifier.
        for v in [
            json!({ "action": "tracer_route", "classe": "tgv", "points": [[0, 0], [10, 0]] }),
            json!({ "action": "tracer_route", "classe": "rue", "points": [[0, 0], [9000, 0]] }),
            json!({ "action": "relief", "pinceau": "lever", "centre": [9000, 0], "rayon_m": 10, "force": 1 }),
            json!({ "action": "sol", "surface": "lave", "centre": [0, 0], "rayon_m": 10 }),
            json!({ "action": "sol", "surface": "bitume", "centre": [9000, 0], "rayon_m": 10 }),
            json!({ "action": "sol_zone", "surface": "dalles", "points": [[0, 0], [10, 10], [10, 0], [0, 10]] }),
            json!({ "action": "supprimer_fichier" }),
            json!({ "action": "enregistrer" }),
        ] {
            assert!(
                commande(&v, &mut ia, &mut edition, &catalogue, &biblio).is_err(),
                "{v}"
            );
        }
        assert_eq!(forme(&ia), avant);
    }

    /// Le MCP voit toute la bibliothèque (sections, recherche, section entière) et pose, transforme, supprime du
    /// décor comme l'interface.
    #[test]
    fn bibliotheque_et_decor_par_le_mcp() {
        let racine = super::super::bibliotheque::racine_assets();
        let biblio = super::super::bibliotheque::charger(&racine);
        let b = biblio.biblio.as_ref().expect("bibliothèque versionnée");
        let catalogue = super::super::modeles::Catalogue::default();
        let mut ia =
            projet(&mcf_carte::Carte::nouvelle(mcf_carte::Manifeste::nouveau("t", 512.0)).expect("carte"));
        let mut edition = Edition::default();

        let tout =
            lister(&json!({ "quoi": "bibliotheque" }), &mut ia, &biblio, &catalogue).expect("sections");
        assert_eq!(tout["total"].as_u64(), Some(b.nombre() as u64));
        assert_eq!(tout["sections"].as_array().map(Vec::len), Some(b.sections.len()));
        // Chaque section se liste en entier, page par page.
        let mut vus = 0;
        for s in &b.sections {
            let mut debut = 0;
            loop {
                let r = lister(
                    &json!({ "quoi": "bibliotheque", "section": s.id, "debut": debut }),
                    &mut ia,
                    &biblio,
                    &catalogue,
                )
                .expect("section");
                let n = r["objets"].as_array().map_or(0, Vec::len);
                vus += n;
                debut += n;
                if n == 0 || debut >= r["total"].as_u64().unwrap_or(0) as usize {
                    break;
                }
            }
        }
        assert_eq!(vus, b.nombre(), "tous les objets sont accessibles");
        let bancs = lister(
            &json!({ "quoi": "bibliotheque", "recherche": "banc" }),
            &mut ia,
            &biblio,
            &catalogue,
        )
        .expect("recherche");
        let banc = bancs["objets"][0]["id"].as_str().expect("un banc").to_owned();

        let v = json!({ "action": "poser_objet", "modele": banc, "position": [10, 20], "cap_deg": 90, "tangage_deg": 10 });
        let r = commande(&v, &mut ia, &mut edition, &catalogue, &biblio).expect("poser");
        let id = r["id"].as_str().expect("id").to_owned();
        let v = json!({ "action": "transformer_objets", "objets": [id], "cap_deg": 90, "roulis_deg": -5, "echelle": 2 });
        commande(&v, &mut ia, &mut edition, &catalogue, &biblio).expect("transformer");
        let d = lister(
            &json!({ "quoi": "decor", "autour": [10, 20], "rayon_m": 1 }),
            &mut ia,
            &biblio,
            &catalogue,
        )
        .expect("décor");
        let o = &d["decor"]["liste"][0];
        assert_eq!(o["position"], json!([10.0, 20.0]), "tourne sur lui-même : {o}");
        assert_eq!(
            (
                o["cap_deg"].as_f64(),
                o["tangage_deg"].as_f64(),
                o["roulis_deg"].as_f64(),
                o["echelle"].as_f64()
            ),
            (Some(180.0), Some(10.0), Some(-5.0), Some(2.0))
        );
        for v in [
            json!({ "action": "poser_objet", "modele": "../secret", "position": [0, 0] }),
            json!({ "action": "poser_objet", "modele": banc, "position": [9000, 0] }),
            json!({ "action": "poser_objet", "modele": banc, "position": [0, 0], "tangage_deg": 400 }),
        ] {
            assert!(
                commande(&v, &mut ia, &mut edition, &catalogue, &biblio).is_err(),
                "{v}"
            );
        }
        commande(
            &json!({ "action": "supprimer", "objets": [id] }),
            &mut ia,
            &mut edition,
            &catalogue,
            &biblio,
        )
        .expect("supprimer");
        assert!(ia.carte.decor.is_empty());

        // Lot : une pose invalide au milieu → aucune pose ; lot valide → une seule annulation.
        let pose = |x: f64| json!({ "modele": banc, "position": [x, 0] });
        let mauvais = json!({ "action": "poser_objets", "objets": [pose(0.0), pose(9000.0), pose(4.0)] });
        assert!(commande(&mauvais, &mut ia, &mut edition, &catalogue, &biblio).is_err());
        assert!(ia.carte.decor.is_empty(), "pose partielle");
        let lot: Vec<Value> = (0..250).map(|i| pose(f64::from(i))).collect();
        let r = commande(
            &json!({ "action": "poser_objets", "objets": lot }),
            &mut ia,
            &mut edition,
            &catalogue,
            &biblio,
        )
        .expect("lot");
        assert_eq!(r["poses"].as_array().map(Vec::len), Some(250));
        // Plus de 200 objets : la pagination et l'emprise donnent accès à tous.
        let page2 = lister(
            &json!({ "quoi": "decor", "debut": 200 }),
            &mut ia,
            &biblio,
            &catalogue,
        )
        .expect("page");
        assert_eq!(page2["decor"]["liste"].as_array().map(Vec::len), Some(50));
        let pres = lister(
            &json!({ "quoi": "decor", "autour": [100, 0], "rayon_m": 2.5 }),
            &mut ia,
            &biblio,
            &catalogue,
        )
        .expect("emprise");
        assert_eq!(pres["decor"]["trouves"].as_u64(), Some(5));
        assert_eq!(pres["decor"]["liste"][0]["position"], json!([100.0, 0.0]));
        commande(
            &json!({ "action": "annuler" }),
            &mut ia,
            &mut edition,
            &catalogue,
            &biblio,
        )
        .expect("annuler");
        assert!(ia.carte.decor.is_empty(), "une seule étape d'historique");
    }

    #[test]
    fn reduction_moyenne_et_ordre_des_canaux() {
        // 4 × 2 en BGRA : moitié gauche bleue, moitié droite rouge ; réduit à 2 × 1.
        let mut d = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                d.extend(if x < 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
            }
        }
        let (w, h, rgb) = reduire(&d, 4, URect::new(0, 0, 4, 2), 2, true);
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgb, vec![0, 0, 255, 255, 0, 0]);
    }
}

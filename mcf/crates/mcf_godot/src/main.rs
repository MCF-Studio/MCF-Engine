//! Convertisseur en ligne de commande `.tscn` (Godot 4) → `.mcfscene.json` (partiel, voir `lib.rs`).
//!
//! ```text
//! cargo run -p mcf_godot -- --godot I:\game_dev\Godot\mcf-2d-rp- [--projet <dossier>] [--dependances] [--ecraser]
//!     res://scenes/missions3d/DeliverySite3D.tscn [autres .tscn…]
//! ```
//!
//! Les scènes sont écrites dans `<projet>/scenes/godot/…` (projet par défaut : `mcf/jeu`). `--dependances` convertit
//! aussi les scènes instanciées (prefabs). Sans `--ecraser`, une scène déjà convertie n'est pas réécrite.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use mcf_carte::bibliotheque::Bibliotheque;
use mcf_godot::{IndexModeles, MAX_OCTETS, convertir, id_scene_pour, res_sur};
use mcf_scene::Projet;

/// Fichiers convertis au plus en une fois.
const MAX_FICHIERS: usize = 5_000;

fn usage() -> ExitCode {
    eprintln!(
        "usage : mcf_godot --godot <projet Godot> [--projet <projet MCF>] [--bibliotheque <bibliotheque.json>] \
         [--dependances] [--ecraser] <res://…tscn | fichier.tscn>…"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let manifeste = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut godot: Option<PathBuf> = None;
    let mut projet = manifeste.join("..").join("..").join("jeu");
    let mut biblio = manifeste
        .join("..")
        .join("mcf_editor")
        .join("assets")
        .join("bibliotheque.json");
    let (mut dependances, mut ecraser) = (false, false);
    let mut entrees = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--godot" => godot = args.next().map(PathBuf::from),
            "--projet" => match args.next() {
                Some(p) => projet = PathBuf::from(p),
                None => return usage(),
            },
            "--bibliotheque" => match args.next() {
                Some(p) => biblio = PathBuf::from(p),
                None => return usage(),
            },
            "--dependances" => dependances = true,
            "--ecraser" => ecraser = true,
            _ if a.starts_with("--") => return usage(),
            _ => entrees.push(a),
        }
    }
    let Some(godot) = godot else { return usage() };
    if entrees.is_empty() {
        return usage();
    }
    let racine = match godot.canonicalize() {
        Ok(r) if r.join("project.godot").is_file() => r,
        _ => {
            eprintln!(
                "{} : projet Godot introuvable (project.godot attendu)",
                godot.display()
            );
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = std::fs::create_dir_all(&projet) {
        eprintln!("{} : {e}", projet.display());
        return ExitCode::FAILURE;
    }
    let projet = match Projet::ouvrir(&projet) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let biblio = match std::fs::read_to_string(&biblio)
        .map_err(|e| e.to_string())
        .and_then(|t| Bibliotheque::depuis_json(&t))
    {
        Ok(b) => Some(b),
        Err(e) => {
            eprintln!("bibliothèque indisponible ({e}) : aucun modèle ne sera retrouvé");
            None
        }
    };
    let index = IndexModeles::new(biblio.as_ref());

    // Entrées : res://… ou chemins de fichiers sous le projet Godot.
    let mut file: VecDeque<String> = VecDeque::new();
    for e in entrees {
        if e.starts_with("res://") {
            file.push_back(e);
            continue;
        }
        match PathBuf::from(&e).canonicalize() {
            Ok(p) if p.starts_with(&racine) => {
                let rel = p
                    .strip_prefix(&racine)
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                file.push_back(format!("res://{rel}"));
            }
            _ => {
                eprintln!("{e} : fichier hors du projet Godot ou introuvable, ignoré");
            }
        }
    }

    let mut vus = HashSet::new();
    let (mut ok, mut echecs, mut sautes) = (0usize, 0usize, 0usize);
    while let Some(res) = file.pop_front() {
        if !vus.insert(res.clone()) {
            continue;
        }
        if vus.len() > MAX_FICHIERS {
            eprintln!("arrêt : plus de {MAX_FICHIERS} fichiers");
            break;
        }
        let Some(id) = id_scene_pour(&res).filter(|_| res_sur(&res)) else {
            eprintln!("✗ {res} : chemin refusé");
            echecs += 1;
            continue;
        };
        if projet.existe(&id) && !ecraser {
            println!("= {res} → {id} (déjà convertie ; --ecraser pour refaire)");
            sautes += 1;
            continue;
        }
        let chemin = racine.join(res.trim_start_matches("res://"));
        let texte = match chemin.canonicalize() {
            Ok(c) if c.starts_with(&racine) => match std::fs::metadata(&c) {
                Ok(m) if m.is_file() && m.len() <= MAX_OCTETS as u64 => {
                    std::fs::read_to_string(&c).map_err(|e| e.to_string())
                }
                Ok(_) => Err("fichier trop gros ou spécial".into()),
                Err(e) => Err(e.to_string()),
            },
            Ok(_) => Err("hors du projet Godot".into()),
            Err(e) => Err(e.to_string()),
        };
        let conversion = texte.and_then(|t| convertir(&t, &index, &res));
        match conversion {
            Ok(c) => {
                if let Err(e) = projet.ecrire(&id, &c.scene) {
                    eprintln!("✗ {res} : {e}");
                    echecs += 1;
                    continue;
                }
                ok += 1;
                println!("✓ {res} → {id} ({} entités)", c.noeuds);
                for a in &c.avertissements {
                    println!("    · {a}");
                }
                if dependances {
                    file.extend(c.dependances);
                } else if !c.dependances.is_empty() {
                    println!(
                        "    · {} scène(s) instanciée(s) non convertie(s) (--dependances)",
                        c.dependances.len()
                    );
                }
            }
            Err(e) => {
                eprintln!("✗ {res} : {e}");
                echecs += 1;
            }
        }
    }
    println!("{ok} convertie(s), {sautes} déjà présente(s), {echecs} échec(s).");
    if echecs > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

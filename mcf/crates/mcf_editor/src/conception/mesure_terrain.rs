//! Mesure CPU sur le relief réel, sans fenêtre et sans écriture de carte.

use std::{
    collections::BTreeSet,
    hash::{DefaultHasher, Hasher},
    hint::black_box,
    path::Path,
    time::Instant,
};

use mcf_carte::Carte;

use super::scene;
use mcf_monde::rendu::TUILE;

/// Compare une référence figée et les deux représentations, avec équivalence complète des maillages.
pub fn mesurer(dossier: &Path) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Err("Utiliser --profile bench-release pour mesurer le terrain.".into());
    }
    let debut = Instant::now();
    let mut carte = Carte::ouvrir(dossier)?;
    let ouverture = debut.elapsed();
    let eau = carte.manifeste.niveau_eau_m;
    let nom = carte.manifeste.nom.clone();
    let troncons = carte.reseau.troncons.len();
    let debut = Instant::now();
    let d = carte.derive();
    let derives = debut.elapsed();
    let t = &d.terrain;
    let mut empreinte = DefaultHasher::new();
    for hauteur in &t.h {
        empreinte.write_u32(hauteur.to_bits());
    }
    println!(
        "# empreinte_terrain_64;{:016x};non_cryptographique",
        empreinte.finish()
    );
    let dimensions = ((t.nx - 1).div_ceil(TUILE), (t.nz - 1).div_ceil(TUILE));
    let mut cellules = BTreeSet::new();
    for z in [0, dimensions.1 / 2, dimensions.1 - 1] {
        for x in [0, dimensions.0 / 2, dimensions.0 - 1] {
            cellules.insert((x, z));
        }
    }
    let cellule = |p: [f64; 2]| {
        let x = (((p[0] - t.origine[0]) / (t.resolution * TUILE as f64))
            .floor()
            .max(0.0) as usize)
            .min(dimensions.0 - 1);
        let z = (((p[1] - t.origine[1]) / (t.resolution * TUILE as f64))
            .floor()
            .max(0.0) as usize)
            .min(dimensions.1 - 1);
        (x, z)
    };
    for route in d.geo.troncons.values().take(3) {
        if let Some(p) = route.axe_rogne.first() {
            cellules.insert(cellule(*p));
        }
    }
    // La référence figée ne sait pas découper les portails. Comparer les mêmes
    // entrées sur les trois chemins et signaler explicitement cette exclusion.
    let grottes: Vec<_> = d
        .grottes
        .values()
        .filter(|g| g.genre != mcf_carte::paysage::GenreSouterrain::Tunnel)
        .collect();
    if grottes.len() != d.grottes.len() {
        println!("# Tunnels exclus des trois variantes : découpe absente de la référence.");
    }
    for grotte in &grottes {
        if let Some([a, b]) = grotte.englobant(grotte.demi_largeur + 1.0) {
            cellules.insert(cellule([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]));
        }
    }
    println!(
        "# carte;{nom};dimensions;{};{};resolution_m;{};troncons;{troncons};grottes;{}",
        t.nx,
        t.nz,
        t.resolution,
        grottes.len()
    );
    println!(
        "# ouverture_ms;{:.3};derives_ms;{:.3}",
        ouverture.as_secs_f64() * 1000.0,
        derives.as_secs_f64() * 1000.0
    );
    println!(
        "# Reference gelee au commit 221027607 ; construction et recentrage, ordre A/B alterne ; hors rendu, GPU et activation ECS."
    );
    println!("tuile_x;tuile_z;essai;reference_ms;plan_3d_ms;seule_3d_ms;sommets;triangles");
    for (x, z) in cellules {
        let xs: Vec<_> = (x * TUILE..=(x * TUILE + TUILE).min(t.nx - 1)).collect();
        let zs: Vec<_> = (z * TUILE..=(z * TUILE + TUILE).min(t.nz - 1)).collect();
        let reference = scene::reference_maillage_terrain::maillage_morceau(t, &xs, &zs, eau, &grottes);
        let double = scene::maillage_morceau(t, &xs, &zs, eau, &grottes);
        let seul = scene::maillage_morceau_3d(t, &xs, &zs, eau, &grottes);
        if reference.0 != double.0 || reference.1 != double.1 || reference.1 != seul {
            return Err(format!(
                "Maillage différent de la référence sur la tuile ({x}, {z})"
            ));
        }
        let sommets = seul.count_vertices();
        let triangles = seul.indices().map_or(0, |i| i.len() / 3);
        drop((reference, double, seul));
        // L'équivalence ci-dessus chauffe les trois chemins ; aucun démarrage à froid n'est revendiqué.
        for essai in 0..7 {
            let mut temps = [0.0; 3];
            let ordre = if essai % 2 == 0 { [0, 1, 2] } else { [2, 1, 0] };
            for mode in ordre {
                let debut = Instant::now();
                match mode {
                    0 => {
                        let (_, m) =
                            scene::reference_maillage_terrain::maillage_morceau(t, &xs, &zs, eau, &grottes);
                        black_box(scene::recentrer(m));
                    }
                    1 => {
                        let (_, m) = scene::maillage_morceau(t, &xs, &zs, eau, &grottes);
                        black_box(scene::recentrer(m));
                    }
                    _ => {
                        black_box(scene::recentrer(scene::maillage_morceau_3d(
                            t, &xs, &zs, eau, &grottes,
                        )));
                    }
                }
                temps[mode] = debut.elapsed().as_secs_f64() * 1000.0;
            }
            println!(
                "{x};{z};{essai};{:.6};{:.6};{:.6};{sommets};{triangles}",
                temps[0], temps[1], temps[2]
            );
        }
    }
    Ok(())
}

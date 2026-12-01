//! Démonstration du paysage : ouvre une carte, y ajoute une rivière qui descend du point le plus haut par la plus
//! forte pente, une grotte creusée dans un flanc, un égout enterré et quelques marqueurs, puis enregistre le tout dans
//! un **nouveau** dossier (la carte d'origine n'est jamais modifiée).
//!
//! `cargo run -p mcf_carte --example paysage_exemple --release -- <carte> <nouveau_dossier>`

use std::path::PathBuf;
use std::time::Instant;

use mcf_carte::{Carte, paysage::GenreSouterrain};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let (Some(source), Some(cible)) = (args.get(1), args.get(2)) else {
        return Err("usage : paysage_exemple <carte> <nouveau_dossier>".into());
    };
    let mut c = Carte::ouvrir(&PathBuf::from(source))?;
    let t0 = Instant::now();
    let mer = c.manifeste.niveau_eau_m.unwrap_or(f64::NEG_INFINITY);
    // Point le plus haut.
    let (sommet, h_max) = {
        let r = &c.relief;
        let i = (0..r.h.len())
            .max_by(|a, b| r.h[*a].total_cmp(&r.h[*b]))
            .ok_or("relief vide")?;
        (r.position(i % r.nx, i / r.nx), f64::from(r.h[i]))
    };
    println!("sommet : ({:.0}, {:.0}) à {h_max:.1} m", sommet[0], sommet[1]);
    // Rivière : on part un peu sous le sommet et on suit la plus forte pente par pas de 25 m jusqu'à la mer.
    let pas = 25.0;
    let mut p = sommet;
    let mut chemin = vec![p];
    for _ in 0..400 {
        let h = c.relief.hauteur(p);
        if h <= mer {
            break;
        }
        let mut meilleur = None;
        for k in 0..32 {
            let a = k as f64 / 32.0 * std::f64::consts::TAU;
            let q = [p[0] + a.cos() * pas, p[1] + a.sin() * pas];
            if !c.manifeste.contient(q) {
                continue;
            }
            let hq = c.relief.hauteur(q);
            if meilleur.is_none_or(|(_, hm)| hq < hm) {
                meilleur = Some((q, hq));
            }
        }
        match meilleur {
            Some((q, hq)) if hq < h - 0.05 => {
                p = q;
                chemin.push(p);
            }
            // Cuvette : on continue tout droit (la rivière creusera).
            _ => {
                let n = chemin.len();
                if n < 2 {
                    break;
                }
                let (a, b) = (chemin[n - 2], chemin[n - 1]);
                p = [b[0] + (b[0] - a[0]), b[1] + (b[1] - a[1])];
                if !c.manifeste.contient(p) {
                    break;
                }
                chemin.push(p);
            }
        }
    }
    // Un point sur quatre : les virages sont arrondis par l'éditeur.
    let points: Vec<_> = chemin
        .iter()
        .step_by(4)
        .copied()
        .chain(chemin.last().copied())
        .collect();
    let riviere = c.tracer_riviere(&points, 10.0, 1.5)?;
    let p_cascade = chemin[chemin.len() / 3];
    let d = c.poser_cascade(riviere, p_cascade, 8.0, 5.0)?;
    let (_, profil) = &c.derive().rivieres[&riviere];
    println!(
        "rivière : {} points cliqués, {:.0} m, dénivelé {:.1} m, {} cascade(s) (dont une posée à {d:.0} m)",
        points.len(),
        profil.abscisses.last().copied().unwrap_or(0.0),
        profil.eau[0] - profil.eau.last().copied().unwrap_or(0.0),
        profil.cascades.len()
    );
    // Grotte : entrée au premier tiers de la descente, à 60 m à côté de la rivière, vers le sommet.
    let e = chemin[chemin.len() * 2 / 3];
    let vers = [sommet[0] - e[0], sommet[1] - e[1]];
    let l = vers[0].hypot(vers[1]).max(1.0);
    let n = [vers[1] / l, -vers[0] / l];
    let entree = [e[0] + n[0] * 60.0, e[1] + n[1] * 60.0];
    let grotte_pts = [
        entree,
        [entree[0] + vers[0] / l * 40.0, entree[1] + vers[1] / l * 40.0],
        [
            entree[0] + vers[0] / l * 90.0 + n[0] * 30.0,
            entree[1] + vers[1] / l * 90.0 + n[1] * 30.0,
        ],
    ];
    let grotte = c.creuser_grotte(&grotte_pts, GenreSouterrain::Grotte, (7.0, 5.0), None)?;
    c.modifier("Nommer la grotte", |tx| {
        tx.paysage().grottes.get_mut(&grotte).ok_or("grotte")?.nom = "Grotte du Torrent".into();
        Ok(())
    })?;
    // Égout enterré à 4 m, le long de la rivière en aval.
    let k = chemin.len() * 5 / 6;
    let egout = [chemin[k], chemin[(k + 4).min(chemin.len() - 1)]];
    let egout = [
        [egout[0][0] - n[0] * 40.0, egout[0][1] - n[1] * 40.0],
        [egout[1][0] - n[0] * 40.0, egout[1][1] - n[1] * 40.0],
    ];
    c.creuser_grotte(&egout, GenreSouterrain::Egout, (3.0, 2.5), Some(4.0))?;
    // Marqueurs.
    for (nom, icone, couleur, q) in [
        ("Source du torrent", "loisirs_riviere", [80, 170, 240], sommet),
        ("Grotte du Torrent", "loisirs_grotte", [190, 140, 90], entree),
        ("Cascade", "loisirs_cascade", [120, 200, 255], p_cascade),
        (
            "Commissariat",
            "services_police",
            [40, 90, 220],
            chemin[chemin.len() - 1],
        ),
        (
            "Pompiers",
            "services_pompiers",
            [220, 50, 40],
            [chemin[chemin.len() - 1][0] + 60.0, chemin[chemin.len() - 1][1]],
        ),
    ] {
        if c.manifeste.contient(q) {
            c.poser_marqueur(nom, (icone, couleur), q)?;
        }
    }
    println!("paysage posé en {:.2} s", t0.elapsed().as_secs_f64());
    c.enregistrer(Some(&PathBuf::from(cible)))?;
    println!("enregistré dans {cible}");
    Ok(())
}

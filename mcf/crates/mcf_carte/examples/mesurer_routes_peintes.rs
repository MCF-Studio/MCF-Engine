//! Mesure reproductible de l'index des longues diagonales ; écrit éventuellement une carte d'essai neuve.

use mcf_carte::{
    Carte, Manifeste,
    routes_peintes::{DessinRoutes, TriangleRoute},
};

fn main() -> Result<(), String> {
    let dessin = DessinRoutes {
        triangles: vec![TriangleRoute {
            points: [[0.0, 0.0], [32000.0, 32000.0], [32000.0, 32006.0]],
            surface: 1,
            priorite: 10,
            contours: 7,
            couleur_plan: [0; 3],
        }],
    };
    let debut = std::time::Instant::now();
    let tuiles = dessin.tuiles([0.0, 0.0], 512.0, (64, 64));
    println!(
        "Diagonale 32 km : ancien rectangle 3969 tuiles ; intersection réelle {} tuiles ; calcul {:?}.",
        tuiles.len(),
        debut.elapsed()
    );
    if let Some(sortie) = std::env::args().nth(1) {
        let mut manifeste = Manifeste::nouveau("essai_longues_routes", 8192.0);
        manifeste.resolution_relief_m = 4.0;
        let mut carte = Carte::nouvelle(manifeste)?;
        let points: Vec<_> = (0..302)
            .map(|i| {
                let x = -3500.0 + i as f64 * 7000.0 / 301.0;
                [x, x * 0.7 + 180.0 * (x / 350.0).sin()]
            })
            .collect();
        carte.tracer_route(mcf_geo::ClasseRoute::Route, &points, 0.0)?;
        carte.enregistrer(Some(std::path::Path::new(&sortie)))?;
        println!("Carte d'essai neuve : {sortie}");
    }
    Ok(())
}

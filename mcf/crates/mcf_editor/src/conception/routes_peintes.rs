//! Index spatial du dessin vectoriel, lu par le matériau du terrain et celui du plan.

use bevy::prelude::*;
use mcf_carte::routes_peintes::DessinRoutes;
use mcf_geo::P2;

/// Cellules par côté de tuile ; elles accélèrent la recherche, sans définir la précision des contours.
pub const CELLULES: usize = 32;

/// Tampon compact : en-tête, plages par cellule, indices groupés par quatre, triangles.
pub fn tampon(dessin: &DessinRoutes, ids: &[usize], origine: P2, cote: f64) -> Result<Vec<Vec4>, String> {
    let mut cases = vec![Vec::<u32>::new(); CELLULES * CELLULES];
    let pas = cote / CELLULES as f64;
    for (local, &id) in ids.iter().enumerate() {
        let [a, b] = dessin.triangles[id].bornes();
        let i = |p: f64, k: usize| (((p - origine[k]) / pas).floor().max(0.0) as usize).min(CELLULES - 1);
        for z in i(a[1] - 0.5, 1)..=i(b[1] + 0.5, 1) {
            for x in i(a[0] - 0.5, 0)..=i(b[0] + 0.5, 0) {
                let coin = [origine[0] + x as f64 * pas, origine[1] + z as f64 * pas];
                if !dessin.triangles[id].touche_rectangle(
                    [coin[0] - 0.5, coin[1] - 0.5],
                    [coin[0] + pas + 0.5, coin[1] + pas + 0.5],
                ) {
                    continue;
                }
                cases[z * CELLULES + x].push(local as u32);
            }
        }
    }
    let nombre: usize = cases.iter().map(Vec::len).sum();
    let listes = 1 + cases.len();
    let triangles = listes + nombre.div_ceil(4);
    let taille = triangles + ids.len() * 4;
    if taille > 1_048_576 {
        return Err("Dessin routier trop dense dans une tuile (limite 16 Mio).".into());
    }
    let mut r = vec![Vec4::ZERO; taille];
    r[0] = Vec4::new(listes as f32, triangles as f32, 0.0, 0.0);
    let mut curseur = 0;
    for (i, c) in cases.into_iter().enumerate() {
        r[1 + i] = Vec4::new(curseur as f32, c.len() as f32, 0.0, 0.0);
        for id in c {
            r[listes + curseur / 4][curseur % 4] = id as f32;
            curseur += 1;
        }
    }
    for (i, &id) in ids.iter().enumerate() {
        let t = &dessin.triangles[id];
        let p = t.points.map(|p| [p[0] - origine[0], p[1] - origine[1]]);
        let j = triangles + i * 4;
        // Distances signées sous forme affine, normalisées une seule fois côté CPU : le fragment
        // n'effectue plus trois racines carrées et divisions pour chaque triangle testé.
        for k in 0..3 {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let longueur = d[0].hypot(d[1]).max(1e-5);
            let n = [-d[1] / longueur, d[0] / longueur];
            r[j + k] = Vec4::new(n[0] as f32, n[1] as f32, (-n[0] * a[0] - n[1] * a[1]) as f32, 0.0);
        }
        r[j].w = t.surface as f32;
        r[j + 1].w = t.priorite as f32;
        r[j + 2].w = t.contours as f32;
        let c = Color::srgb_u8(t.couleur_plan[0], t.couleur_plan[1], t.couleur_plan[2]).to_linear();
        r[j + 3] = Vec4::new(c.red, c.green, c.blue, 0.0);
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcf_carte::routes_peintes::TriangleRoute;

    #[test]
    fn index_et_plans_precis_loin_de_l_origine() {
        let t = TriangleRoute {
            points: [
                [1_000_000.0, 1_000_000.0],
                [1_000_512.0, 1_000_512.0],
                [1_000_512.0, 1_000_513.0],
            ],
            surface: 1,
            priorite: 10,
            contours: 7,
            couleur_plan: [10, 20, 30],
        };
        let d = DessinRoutes { triangles: vec![t] };
        let data = tampon(&d, &[0], [1_000_000.0; 2], 512.0).expect("index");
        let references: f32 = data[1..=CELLULES * CELLULES].iter().map(|c| c.y).sum();
        assert!(
            references < 160.0,
            "{references} références au lieu de 1024 par simple englobant"
        );
        let debut = data[0].y as usize;
        for q in [[250.0, 250.2], [250.0, 300.0], [-10.0, 0.0], [510.0, 510.8]] {
            let gpu = data[debut..debut + 3]
                .iter()
                .all(|e| e.x * q[0] as f32 + e.y * q[1] as f32 + e.z >= -0.0001);
            assert_eq!(
                gpu,
                d.triangles[0].contient([q[0] + 1_000_000.0, q[1] + 1_000_000.0]),
                "{q:?}"
            );
        }
    }
}

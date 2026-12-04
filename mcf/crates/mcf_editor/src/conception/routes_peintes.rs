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
        let p = t
            .points
            .map(|p| Vec2::new((p[0] - origine[0]) as f32, (p[1] - origine[1]) as f32));
        let j = triangles + i * 4;
        r[j] = Vec4::new(p[0].x, p[0].y, p[1].x, p[1].y);
        r[j + 1] = Vec4::new(p[2].x, p[2].y, t.surface as f32, t.priorite as f32);
        r[j + 2] = Vec4::new(t.contours as f32, 0.0, 0.0, 0.0);
        let c = Color::srgb_u8(t.couleur_plan[0], t.couleur_plan[1], t.couleur_plan[2]).to_linear();
        r[j + 3] = Vec4::new(c.red, c.green, c.blue, 0.0);
    }
    Ok(r)
}

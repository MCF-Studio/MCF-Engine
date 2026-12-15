//! Maillages du terrain, repris tels quels de l'éditeur (`conception/scene.rs`, 2026-12-05) : mêmes sommets, mêmes
//! octets. Un morceau = une grille d'échantillons `xs` × `zs` du terrain final ; la 3D (éclairée, texturée) et le
//! Plan de l'éditeur (aplat coloré) partagent les mêmes positions.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use mcf_carte::{
    paysage::GeoGrotte,
    relief::{self, Relief},
};
use mcf_geo::P2;

/// Côté d'une tuile de terrain, en échantillons de relief (128 × 4 m = 512 m). Même découpage pour le terrain
/// grossier, le terrain fin et le Plan de l'éditeur : chaque tuile fine remplace exactement son morceau grossier.
pub const TUILE: usize = 128;

/// Tangente d'une surface de normale `n` dont la texture avance selon `u` (direction monde) et `v` : `u` projeté sur
/// la surface, `w` tel que `w · (n × t)` pointe vers les `v` croissants (convention MikkTSpace de Bevy).
pub fn tangente(n: Vec3, u: Vec3, v: Vec3) -> [f32; 4] {
    let mut t = (u - n * n.dot(u)).normalize_or_zero();
    if t == Vec3::ZERO {
        t = n.any_orthonormal_vector();
    }
    let w = if n.cross(t).dot(v) >= 0.0 { 1.0 } else { -1.0 };
    [t.x, t.y, t.z, w]
}

/// Tangentes par sommet d'un maillage en triangles quelconques (`indices`), tirées des coordonnées de texture
/// (dérivées de la position selon `u` et `v`, cumulées sur les triangles du sommet), puis projetées sur la normale
/// ([`tangente`]). Toujours **un** résultat par sommet : un maillage dont les tangentes manquent est tronqué par Bevy
/// (« Vertex_Tangent has a different vertex count »), et tout le lot devient invisible. Sommet sans triangle utile
/// (indice hors bornes, texture dégénérée) : tangente selon +X, `v` vers le bas.
pub fn tangentes_par_uv(
    positions: &[[f32; 3]],
    normales: &[[f32; 3]],
    uv: &[[f32; 2]],
    indices: &[u32],
) -> Vec<[f32; 4]> {
    let n = positions.len();
    let mut du = vec![Vec3::ZERO; n];
    let mut dv = vec![Vec3::ZERO; n];
    if normales.len() == n && uv.len() == n {
        for t in indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| i as usize);
            if a >= n || b >= n || c >= n {
                continue;
            }
            let (p0, p1, p2) = (
                Vec3::from_array(positions[a]),
                Vec3::from_array(positions[b]),
                Vec3::from_array(positions[c]),
            );
            let (t0, t1, t2) = (
                Vec2::from_array(uv[a]),
                Vec2::from_array(uv[b]),
                Vec2::from_array(uv[c]),
            );
            let (e1, e2) = (p1 - p0, p2 - p0);
            let (s1, s2) = (t1 - t0, t2 - t0);
            let det = s1.x * s2.y - s2.x * s1.y;
            if !det.is_finite() || det.abs() <= 1e-12 {
                continue;
            }
            let su = (e1 * s2.y - e2 * s1.y) / det;
            let sv = (e2 * s1.x - e1 * s2.x) / det;
            if !(su.is_finite() && sv.is_finite()) {
                continue;
            }
            for i in [a, b, c] {
                du[i] += su;
                dv[i] += sv;
            }
        }
    }
    (0..n)
        .map(|i| {
            let normale = normales
                .get(i)
                .map(|v| Vec3::from_array(*v))
                .filter(|v| v.is_finite() && *v != Vec3::ZERO)
                .unwrap_or(Vec3::Y)
                .normalize();
            let (u, v) = if du[i] != Vec3::ZERO {
                (du[i], dv[i])
            } else {
                (Vec3::X, Vec3::NEG_Y)
            };
            tangente(normale, u, v)
        })
        .collect()
}

/// Tangente d'une surface plaquée vue du dessus (u = +X, v = +Z).
pub fn tangente_sol(n: Vec3) -> [f32; 4] {
    tangente(n, Vec3::X, Vec3::Z)
}

/// Couleur sRGB flottante → couleur linéaire de sommet.
pub fn lin_f(c: [f32; 3]) -> [f32; 4] {
    let l = Color::srgb(c[0], c[1], c[2]).to_linear();
    [l.red, l.green, l.blue, 1.0]
}

/// Teinte 3D du terrain (multiplie la texture d'herbe) : plus sèche en altitude, minérale dans les pentes fortes,
/// sombre et vaseuse sous l'eau. L'estompage vient de l'éclairage, pas de la teinte.
pub fn teinte_terrain(h: f64, n: [f64; 3], eau: Option<f64>) -> [f32; 3] {
    if eau.is_some_and(|e| h < e) {
        return [0.55, 0.52, 0.42];
    }
    // Teinte d'altitude du plan, ramenée à son maximum (on garde la nuance, pas la luminosité).
    let c = relief::couleur_plan(h, [0.0, 1.0, 0.0], None);
    let m = c[0].max(c[1]).max(c[2]).max(1e-3);
    let alt = c.map(|x| 0.55 + 0.45 * x / m);
    // Pente : 0 à plat, 1 à la verticale ; la roche apparaît à partir d'environ 30°.
    let pente = (1.0 - n[1].clamp(0.0, 1.0)) as f32;
    let t = ((pente - 0.12) / 0.3).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let roche = [0.78, 0.70, 0.62];
    [0, 1, 2].map(|k| alt[k] * (1.0 - t) + roche[k] * t)
}

/// Deux rectangles `(min, max)` se touchent (bords compris).
pub(crate) fn se_touchent(a: &[P2; 2], b: &[P2; 2]) -> bool {
    a[0][0] <= b[1][0] && b[0][0] <= a[1][0] && a[0][1] <= b[1][1] && b[0][1] <= a[1][1]
}

/// Un morceau du terrain grossier : premier échantillon `(x0, z0)` et échantillons affichés sur chaque axe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecoupeMorceau {
    /// Premier échantillon du morceau sur l'axe X.
    pub x0: usize,
    /// Premier échantillon du morceau sur l'axe Z.
    pub z0: usize,
    /// Indices (dans le relief) des échantillons affichés sur l'axe X : sous-échantillonnage, dernier compris.
    pub xs: Vec<usize>,
    /// Indices des échantillons affichés sur l'axe Z.
    pub zs: Vec<usize>,
}

/// Rectangle `(min, max)` (m) du morceau de premier échantillon `(x0, z0)`.
pub fn rect_morceau(t: &Relief, x0: usize, z0: usize) -> [P2; 2] {
    let x1 = (x0 + TUILE).min(t.nx.saturating_sub(1));
    let z1 = (z0 + TUILE).min(t.nz.saturating_sub(1));
    [t.position(x0, z0), t.position(x1, z1)]
}

/// Morceaux du terrain grossier : [`TUILE`] échantillons de côté, avec les échantillons affichés. Au plus ~1024
/// échantillons par côté de carte sont affichés : au-delà, la grille est sous-échantillonnée (le terrain final reste à
/// pleine résolution, et la 3D proche est à pleine résolution : tuiles fines).
pub fn morceaux_terrain(t: &Relief) -> Vec<DecoupeMorceau> {
    let mut v = Vec::new();
    if t.nx < 2 || t.nz < 2 {
        return v;
    }
    let pas = t.nx.max(t.nz).div_ceil(1024).max(1);
    let mut z0 = 0;
    while z0 + 1 < t.nz {
        let z1 = (z0 + TUILE).min(t.nz - 1);
        let mut x0 = 0;
        while x0 + 1 < t.nx {
            let x1 = (x0 + TUILE).min(t.nx - 1);
            let xs = echantillons(x1 - x0 + 1, pas)
                .into_iter()
                .map(|i| x0 + i)
                .collect();
            let zs = echantillons(z1 - z0 + 1, pas)
                .into_iter()
                .map(|i| z0 + i)
                .collect();
            v.push(DecoupeMorceau { x0, z0, xs, zs });
            x0 = x1;
        }
        z0 = z1;
    }
    v
}

/// Échantillons d'un axe de `0` à `n - 1` au pas `pas` (le dernier toujours inclus).
pub fn echantillons(n: usize, pas: usize) -> Vec<usize> {
    (0..n)
        .step_by(pas)
        .chain((!(n - 1).is_multiple_of(pas)).then_some(n - 1))
        .collect()
}

/// Ramène les sommets d'un maillage autour de son centre et rend le `Transform` qui le replace. Indispensable avec
/// `VisibilityRange` : le fondu calculé par la carte graphique mesure la distance à l'**origine** de l'objet, pas à sa
/// boîte ; un morceau aux sommets en coordonnées du monde (origine au centre de la carte) serait jugé à des kilomètres.
pub fn recentrer(mut mesh: Mesh) -> (Mesh, Transform) {
    use bevy::mesh::VertexAttributeValues;
    let mut centre = Vec3::ZERO;
    if let Some(VertexAttributeValues::Float32x3(pos)) = mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
        && !pos.is_empty()
    {
        let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for p in pos.iter() {
            min = min.min(Vec3::from(*p));
            max = max.max(Vec3::from(*p));
        }
        centre = (min + max) / 2.0;
        for p in pos.iter_mut() {
            *p = (Vec3::from(*p) - centre).to_array();
        }
    }
    (mesh, Transform::from_translation(centre))
}

/// Maillages (Plan, 3D) d'un morceau en une seule passe : échantillons `xs` × `zs` du relief, couleur de sommet du
/// Plan donnée par `couleur_plan(h, normale)`. La 3D découpe les tunnels selon leur voûte et
/// retire les triangles centrés dans les autres souterrains. Le Plan garde tout.
pub fn maillage_morceau(
    t: &Relief,
    xs: &[usize],
    zs: &[usize],
    eau: Option<f64>,
    grottes: &[&GeoGrotte],
    couleur_plan: impl Fn(f64, [f64; 3]) -> [f32; 4],
) -> (Mesh, Mesh) {
    let (plan, trois_d) = construire::<true, true>(t, xs, zs, eau, grottes, couleur_plan);
    (
        plan.expect("le Plan est demandé"),
        trois_d.expect("la 3D est demandée"),
    )
}

/// Maillage 3D seul d'un morceau (terrain grossier, tuile fine), sans couleurs ni tampons du Plan.
pub fn maillage_morceau_3d(
    t: &Relief,
    xs: &[usize],
    zs: &[usize],
    eau: Option<f64>,
    grottes: &[&GeoGrotte],
) -> Mesh {
    construire::<false, true>(t, xs, zs, eau, grottes, |_, _| [0.0; 4])
        .1
        .expect("la 3D est demandée")
}

/// Maillage du Plan seul d'un morceau (aplat, couleurs `couleur_plan(h, normale)`, aucune grotte percée).
pub fn maillage_plan(
    t: &Relief,
    xs: &[usize],
    zs: &[usize],
    couleur_plan: impl Fn(f64, [f64; 3]) -> [f32; 4],
) -> Mesh {
    construire::<true, false>(t, xs, zs, None, &[], couleur_plan)
        .0
        .expect("le Plan est demandé")
}

fn construire<const PLAN: bool, const TROIS_D: bool>(
    t: &Relief,
    xs: &[usize],
    zs: &[usize],
    eau: Option<f64>,
    grottes: &[&GeoGrotte],
    couleur_plan: impl Fn(f64, [f64; 3]) -> [f32; 4],
) -> (Option<Mesh>, Option<Mesh>) {
    let (nx, nz) = (xs.len(), zs.len());
    let n3 = if TROIS_D { nx * nz } else { 0 };
    let mut pos = Vec::with_capacity(nx * nz);
    let mut nor = Vec::with_capacity(nx * nz);
    let mut col_plan = Vec::with_capacity(if PLAN { nx * nz } else { 0 });
    let mut col_3d = Vec::with_capacity(n3);
    let mut uv = Vec::with_capacity(n3);
    let mut tan = Vec::with_capacity(n3);
    for &iz in zs {
        for &ix in xs {
            let p = t.position(ix, iz);
            let h = f64::from(t.h[t.index(ix, iz)]);
            let n = t.normale(p);
            pos.push([p[0] as f32, h as f32, p[1] as f32]);
            nor.push(n.map(|c| c as f32));
            if PLAN {
                col_plan.push(couleur_plan(h, n));
            }
            if TROIS_D {
                col_3d.push(lin_f(teinte_terrain(h, n, eau)));
                uv.push([p[0] as f32, p[1] as f32]);
                tan.push(tangente_sol(Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32)));
            }
        }
    }
    let mut idx = Vec::with_capacity((nx - 1) * (nz - 1) * 6);
    for j in 0..nz - 1 {
        for i in 0..nx - 1 {
            let a = (j * nx + i) as u32;
            let b = a + 1;
            let c = a + nx as u32;
            let d = c + 1;
            // Face avant vers +Y (sens direct vu du dessus avec +Z vers le bas de l'écran).
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let plan = PLAN.then(|| {
        let m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let (p, n, i) = if TROIS_D {
            (pos.clone(), nor.clone(), idx.clone())
        } else {
            (
                std::mem::take(&mut pos),
                std::mem::take(&mut nor),
                std::mem::take(&mut idx),
            )
        };
        m.with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, p)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, n)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, std::mem::take(&mut col_plan))
            .with_inserted_indices(Indices::U32(i))
    });
    if !TROIS_D {
        return (plan, None);
    }
    // Grottes qui touchent ce morceau : seuls leurs triangles sont testés.
    let rect = [t.position(xs[0], zs[0]), t.position(xs[nx - 1], zs[nz - 1])];
    let proches: Vec<&GeoGrotte> = grottes
        .iter()
        .copied()
        .filter(|g| {
            g.englobant(g.demi_largeur + 1.0)
                .is_some_and(|r| se_touchent(&r, &rect))
        })
        .collect();
    let mut idx_3d = idx;
    if !proches.is_empty() {
        let coin = |p: P2, y| Vec3::new(p[0] as f32, y, p[1] as f32);
        let tunnels = super::tunnel::tranches(
            proches.iter().copied(),
            coin(rect[0], f32::MIN),
            coin(rect[1], f32::MAX),
        );
        let autres: Vec<_> = proches
            .into_iter()
            .filter(|g| g.genre != mcf_carte::paysage::GenreSouterrain::Tunnel)
            .collect();
        let indices = std::mem::take(&mut idx_3d);
        idx_3d.reserve(indices.len());
        for tri in indices.as_chunks::<3>().0 {
            let points = tri.map(|k| Vec3::from_array(pos[k as usize]));
            if !autres.is_empty() {
                let c = points
                    .map(|p| p.as_dvec3())
                    .into_iter()
                    .sum::<bevy::math::DVec3>()
                    / 3.0;
                if autres.iter().any(|g| g.perce([c.x, c.z], c.y, 0.3)) {
                    continue;
                }
            }
            let Some(polys) = super::tunnel::decouper(points, &tunnels) else {
                idx_3d.extend(tri);
                continue;
            };
            for poly in polys {
                let mut sommets = Vec::with_capacity(poly.len());
                for p in poly {
                    if let Some(i) = points.iter().position(|&q| q == p) {
                        sommets.push(tri[i]);
                        continue;
                    }
                    sommets.push(pos.len() as u32);
                    let n = t.normale([f64::from(p.x), f64::from(p.z)]);
                    pos.push(p.to_array());
                    nor.push(n.map(|v| v as f32));
                    col_3d.push(lin_f(teinte_terrain(f64::from(p.y), n, eau)));
                    uv.push([p.x, p.z]);
                    tan.push(tangente_sol(Vec3::from_array(n.map(|v| v as f32))));
                }
                for paire in sommets[1..].windows(2) {
                    idx_3d.extend([sommets[0], paire[0], paire[1]]);
                }
            }
        }
    }
    // Le Plan n'a pas de texture : UV et tangentes seulement pour la 3D.
    let trois_d = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col_3d)
        .with_inserted_indices(Indices::U32(idx_3d))
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tan);
    (plan, Some(trois_d))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Quadrilatère vertical (u le long de +X, v vers le bas) : même tangente que l'ancienne règle « selon
    /// p[0] → p[1], v vers le bas ». Sommets sans triangle ou indices hors bornes : une tangente quand même.
    #[test]
    fn tangentes_par_uv_quad_et_cas_limites() {
        let pos = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [5.0, 5.0, 5.0],
        ];
        let nor = [[0.0, 0.0, 1.0]; 5];
        let uv = [[0.0, 1.0], [2.0, 1.0], [2.0, 0.0], [0.0, 0.0], [0.0, 0.0]];
        let t = tangentes_par_uv(&pos, &nor, &uv, &[0, 1, 2, 0, 2, 3, 0, 1, 99]);
        assert_eq!(t.len(), 5);
        let attendu = tangente(Vec3::Z, Vec3::X, Vec3::NEG_Y);
        for v in &t[..4] {
            for k in 0..4 {
                assert!((v[k] - attendu[k]).abs() < 1e-5, "{v:?} {attendu:?}");
            }
        }
        assert!(t[4].iter().all(|c| c.is_finite()));
        assert_eq!(tangentes_par_uv(&pos, &nor[..2], &uv, &[0, 1, 2]).len(), 5);
    }

    fn relief_test() -> Relief {
        Relief {
            nx: 7,
            nz: 6,
            resolution: 4.0,
            origine: [1000.0, -1000.0],
            h: (0..42)
                .map(|i| (i % 7) as f32 * 0.4 + (i / 7) as f32 * 0.2)
                .collect(),
        }
    }

    #[test]
    fn decoupe_du_tunnel_dans_une_grande_maille_sans_trou_aux_portails() {
        let mut t = relief_test();
        t.h.fill(0.);
        let g = GeoGrotte {
            genre: mcf_carte::paysage::GenreSouterrain::Tunnel,
            axe: (0..=16).map(|i| [1004. + f64::from(i), -990.]).collect(),
            sols: vec![0.; 17],
            demi_largeur: 3.,
            hauteur: 5.,
        };
        for (xs, zs) in [(vec![0, 6], vec![0, 5]), ((0..7).collect(), (0..6).collect())] {
            let couleur = |_, _| [1.; 4];
            let (plan, mesh) = maillage_morceau(&t, &xs, &zs, None, &[&g], couleur);
            assert!(plan == maillage_plan(&t, &xs, &zs, couleur));
            assert!(mesh == maillage_morceau_3d(&t, &xs, &zs, None, &[&g]));
            let positions = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .expect("positions")
                .as_float3()
                .expect("xyz");
            let indices: Vec<_> = mesh.indices().expect("indices").iter().collect();
            let mut aire = 0.;
            for tri in indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| Vec3::from_array(positions[i]));
                let centre = (a + b + c) / 3.;
                assert!(
                    !(1004.01..1019.99).contains(&centre.x) || (centre.z + 990.).abs() > 2.95,
                    "{a:?} {b:?} {c:?}"
                );
                aire += (b - a).cross(c - a).y * 0.5;
            }
            // La route recouvre le terrain de 2 cm de chaque côté.
            assert!((aire - (24. * 20. - 16. * 5.96)).abs() < 0.15, "aire {aire}");
        }
    }

    #[test]
    fn plan_seul_et_3d_seule_identiques_a_la_passe_double() {
        let t = relief_test();
        let couleur = |h: f64, n: [f64; 3]| lin_f(relief::couleur_plan(h, n, Some(1.0)));
        for (xs, zs) in [
            (vec![0, 1, 2, 3, 4, 5, 6], vec![0, 1, 2, 3, 4, 5]),
            (vec![0, 2, 6], vec![0, 3, 5]),
        ] {
            let (plan, trois_d) = maillage_morceau(&t, &xs, &zs, Some(1.0), &[], couleur);
            assert!(plan == maillage_plan(&t, &xs, &zs, couleur), "Plan différent");
            assert!(
                trois_d == maillage_morceau_3d(&t, &xs, &zs, Some(1.0), &[]),
                "3D différente"
            );
        }
    }

    #[test]
    fn morceaux_couvrent_la_carte_sans_trou() {
        let t = Relief {
            nx: 300,
            nz: 130,
            resolution: 4.0,
            origine: [0.0, 0.0],
            h: vec![0.0; 300 * 130],
        };
        let m = morceaux_terrain(&t);
        // 299 intervalles en X : 128 + 128 + 43 ; 129 en Z : 128 + 1.
        assert_eq!(m.len(), 3 * 2);
        assert_eq!(m.iter().map(|d| d.x0).max(), Some(256));
        assert!(
            m.iter()
                .all(|d| *d.xs.last().unwrap_or(&0) == (d.x0 + TUILE).min(299))
        );
    }

    /// `w · (n × t)` doit pointer vers les `v` croissants, sinon les cartes de normales sont inversées.
    fn bitangente(n: Vec3, t: [f32; 4]) -> Vec3 {
        n.cross(Vec3::new(t[0], t[1], t[2])) * t[3]
    }

    #[test]
    fn tangente_du_sol_suit_les_uv_monde() {
        let t = tangente_sol(Vec3::Y);
        assert_eq!([t[0], t[1], t[2]], [1.0, 0.0, 0.0]);
        assert!(bitangente(Vec3::Y, t).abs_diff_eq(Vec3::Z, 1e-6));
        let n = Vec3::new(0.6, 0.8, 0.0);
        let t = tangente_sol(n);
        assert!(Vec3::new(t[0], t[1], t[2]).dot(n).abs() < 1e-6);
    }

    #[test]
    fn tangente_dun_mur_descend_avec_v() {
        let n = Vec3::Z;
        let t = tangente(n, Vec3::X, Vec3::NEG_Y);
        assert!(bitangente(n, t).abs_diff_eq(Vec3::NEG_Y, 1e-6));
    }

    #[test]
    fn teinte_du_terrain_devient_minerale_dans_les_pentes() {
        let plat = teinte_terrain(10.0, [0.0, 1.0, 0.0], None);
        let raide = teinte_terrain(10.0, [0.8, 0.6, 0.0], None);
        assert!(plat[1] > plat[0], "herbe : vert dominant {plat:?}");
        assert!(raide[0] >= raide[1], "pente : roche {raide:?}");
    }
}

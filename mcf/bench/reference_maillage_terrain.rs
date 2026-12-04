//! Référence figée au commit 221027607, réservée aux mesures et tests d’équivalence.
//! Conserve volontairement le calcul Plan + 3D avant optimisation.

use super::*;

pub(crate) fn maillage_morceau(
    t: &Relief,
    xs: &[usize],
    zs: &[usize],
    eau: Option<f64>,
    grottes: &[&mcf_carte::paysage::GeoGrotte],
) -> (Mesh, Mesh) {
    let (nx, nz) = (xs.len(), zs.len());
    let mut pos = Vec::with_capacity(nx * nz);
    let mut nor = Vec::with_capacity(nx * nz);
    let mut col_plan = Vec::with_capacity(nx * nz);
    let mut col_3d = Vec::with_capacity(nx * nz);
    let mut uv = Vec::with_capacity(nx * nz);
    let mut tan = Vec::with_capacity(nx * nz);
    for &iz in zs {
        for &ix in xs {
            let p = t.position(ix, iz);
            let h = f64::from(t.h[t.index(ix, iz)]);
            let n = t.normale(p);
            pos.push([p[0] as f32, h as f32, p[1] as f32]);
            nor.push(n.map(|c| c as f32));
            col_plan.push(lin_f(relief::couleur_plan(h, n, eau)));
            col_3d.push(lin_f(teinte_terrain(h, n, eau)));
            uv.push([p[0] as f32, p[1] as f32]);
            tan.push(tangente_sol(Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32)));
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
    // Grottes qui touchent ce morceau : seuls leurs triangles sont testés.
    let rect = [t.position(xs[0], zs[0]), t.position(xs[nx - 1], zs[nz - 1])];
    let proches: Vec<&mcf_carte::paysage::GeoGrotte> = grottes
        .iter()
        .copied()
        .filter(|g| {
            g.englobant(g.demi_largeur + 1.0)
                .is_some_and(|r| se_touchent(&r, &rect))
        })
        .collect();
    let idx_3d: Vec<u32> = if proches.is_empty() {
        idx.clone()
    } else {
        idx.as_chunks::<3>()
            .0
            .iter()
            .filter(|tri| {
                let c = tri.iter().fold([0.0f64; 3], |s, &k| {
                    let p = pos[k as usize];
                    [
                        s[0] + f64::from(p[0]),
                        s[1] + f64::from(p[1]),
                        s[2] + f64::from(p[2]),
                    ]
                });
                let (p, h) = ([c[0] / 3.0, c[2] / 3.0], c[1] / 3.0);
                !proches.iter().any(|g| g.perce(p, h, 0.3))
            })
            .flatten()
            .copied()
            .collect()
    };
    let fabriquer = |col: Vec<[f32; 4]>, idx: Vec<u32>| {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
            .with_inserted_indices(Indices::U32(idx))
    };
    // Le Plan n'a pas de texture : UV et tangentes seulement pour la 3D.
    let trois_d = fabriquer(col_3d, idx_3d)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tan);
    (fabriquer(col_plan, idx), trois_d)
}

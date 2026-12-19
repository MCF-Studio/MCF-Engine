//! Maillages du terrain, repris tels quels de l'éditeur (`conception/scene.rs`, 2026-12-05) : mêmes sommets, mêmes
//! octets. Un morceau = une grille d'échantillons `xs` × `zs` du terrain final ; la 3D (éclairée, texturée) et le
//! Plan de l'éditeur (aplat coloré) partagent les mêmes positions.
//!
//! **Règle (validée le 2026-12-16, `docs/origine-rendu.md`) : toute répétition de texture posée sur un maillage du
//! monde divise [`PERIODE_UV_M`] (60 m).** Les coordonnées de texture d'un maillage local partent d'un multiple de
//! 60 m ([`RepereMaillage`]) : une répétition qui ne divise pas 60 m montre un raccord au bord de chaque morceau.
//! Contrôle : [`repetition_valide`].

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

/// Période commune (m) des coordonnées de texture des maillages du monde. L'origine des coordonnées de texture d'un
/// maillage local ([`RepereMaillage::uv`]) est un multiple de cette période : une texture dont la répétition divise
/// 60 m (2, 2,5, 3, 4, 5, 6 m…) tombe donc au même endroit qu'avec des coordonnées en mètres absolus, et se raccorde
/// d'un morceau au suivant. **Toute répétition posée sur un maillage du monde doit diviser 60 m.**
pub const PERIODE_UV_M: f64 = 60.0;

/// Vrai si une texture répétée tous les `repetition_m` mètres se raccorde d'un maillage local au suivant : la
/// répétition est finie, positive, et divise [`PERIODE_UV_M`] (2, 2,5, 3, 4, 5, 6 m… ; pas 7 m).
pub fn repetition_valide(repetition_m: f32) -> bool {
    if !(repetition_m.is_finite() && repetition_m > 0.0) {
        return false;
    }
    let tours = PERIODE_UV_M / f64::from(repetition_m);
    // Tolérance : une répétition comme 0,3 m n'est pas exacte en `f32`.
    tours >= 0.5 && (tours - tours.round()).abs() < 1e-4
}

/// Repère local d'un maillage du monde (`docs/origine-rendu.md`, étape 1).
///
/// Les sommets sont calculés en `f64` relativement à `origine`, puis passés en `f32` : à 14 km de l'origine du monde,
/// un sommet local d'un morceau de 512 m est à moins de 0,02 mm du vrai point, contre 0,5 mm pour une coordonnée
/// monde (pas de 1 mm). Même principe pour les coordonnées de texture, relatives à `uv`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepereMaillage {
    /// Origine des positions (m, coordonnées monde `[x, y, z]`). Chaque composante est **exacte en `f32`** : deux
    /// morceaux voisins retrouvent alors les mêmes sommets à leur bord commun.
    pub origine: [f64; 3],
    /// Origine des coordonnées de texture (m, `[x, z]`) : multiple de [`PERIODE_UV_M`].
    pub uv: P2,
}

impl RepereMaillage {
    /// Repère du monde : sommets et coordonnées de texture en mètres absolus (ancien comportement).
    pub const MONDE: Self = Self {
        origine: [0.0; 3],
        uv: [0.0; 2],
    };

    /// Repère d'un maillage de boîte `(min, max)` (m, coordonnées monde) : origine au centre de la boîte, arrondie à
    /// la valeur `f32` la plus proche. Le centre (et non un coin) : les valeurs locales sont les plus petites, et
    /// une portée de visibilité sans `use_aabb` mesure la distance à l'origine de l'objet. Boîte non finie :
    /// [`RepereMaillage::MONDE`].
    pub fn autour(min: [f64; 3], max: [f64; 3]) -> Self {
        let origine = [0, 1, 2].map(|k| f64::from(((min[k] + max[k]) * 0.5) as f32));
        if !origine.iter().all(|v| v.is_finite()) {
            return Self::MONDE;
        }
        // Le multiple de la période le plus proche du centre : les coordonnées de texture locales restent petites.
        let uv = [origine[0], origine[2]].map(|v| (v / PERIODE_UV_M).round() * PERIODE_UV_M);
        Self { origine, uv }
    }

    /// Translation de rendu du maillage pour une origine de rendu nulle (exacte : voir [`RepereMaillage::origine`]).
    pub fn translation(&self) -> Vec3 {
        bevy::math::DVec3::from_array(self.origine).as_vec3()
    }

    /// Position monde `[x, y, z]` (m) → sommet local : la différence est faite en `f64`, puis passée en `f32`.
    pub fn local(&self, p: [f64; 3]) -> [f32; 3] {
        [0, 1, 2].map(|k| (p[k] - self.origine[k]) as f32)
    }

    /// Point du plan `[x, z]` (m) → coordonnées de texture locales (m).
    pub fn uv_local(&self, p: P2) -> [f32; 2] {
        [(p[0] - self.uv[0]) as f32, (p[1] - self.uv[1]) as f32]
    }
}

impl Default for RepereMaillage {
    fn default() -> Self {
        Self::MONDE
    }
}

/// Ramène les sommets d'un maillage autour de son centre et rend le `Transform` qui le replace. Indispensable avec
/// `VisibilityRange` : le fondu calculé par la carte graphique mesure la distance à l'**origine** de l'objet, pas à sa
/// boîte ; un morceau aux sommets en coordonnées du monde (origine au centre de la carte) serait jugé à des kilomètres.
///
/// **Ne rend pas la précision** : les sommets reçus sont déjà des `f32` en coordonnées monde (pas de 1 mm à 14 km).
/// Un maillage neuf se construit dans un [`RepereMaillage`] (terrain : [`maillage_morceau_3d_local`]). Reste en
/// service pour le bâti en blocs et l'éditeur, jusqu'à leur passage au repère local.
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
    let (plan, trois_d) =
        construire::<true, true>(t, xs, zs, eau, grottes, couleur_plan, RepereMaillage::MONDE);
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
    construire::<false, true>(t, xs, zs, eau, grottes, |_, _| [0.0; 4], RepereMaillage::MONDE)
        .1
        .expect("la 3D est demandée")
}

/// Maillage 3D seul d'un morceau, **dans son repère local** : mêmes triangles que [`maillage_morceau_3d`], sommets
/// relatifs à l'origine rendue et coordonnées de texture relatives à [`RepereMaillage::uv`]. L'entité du morceau se
/// place à [`RepereMaillage::translation`]. Remplace `recentrer(maillage_morceau_3d(..))`, qui soustrayait le centre
/// après l'arrondi en `f32`.
pub fn maillage_morceau_3d_local(
    t: &Relief,
    xs: &[usize],
    zs: &[usize],
    eau: Option<f64>,
    grottes: &[&GeoGrotte],
) -> (Mesh, RepereMaillage) {
    let repere = repere_morceau(t, xs, zs);
    let mesh = construire::<false, true>(t, xs, zs, eau, grottes, |_, _| [0.0; 4], repere)
        .1
        .expect("la 3D est demandée");
    (mesh, repere)
}

/// Repère local du morceau d'échantillons `xs` × `zs` : centre de sa boîte (hauteurs comprises).
fn repere_morceau(t: &Relief, xs: &[usize], zs: &[usize]) -> RepereMaillage {
    let (Some(&x0), Some(&x1), Some(&z0), Some(&z1)) = (xs.first(), xs.last(), zs.first(), zs.last()) else {
        return RepereMaillage::MONDE;
    };
    let (a, b) = (t.position(x0, z0), t.position(x1, z1));
    let (mut bas, mut haut) = (f64::INFINITY, f64::NEG_INFINITY);
    for &iz in zs {
        for &ix in xs {
            let h = f64::from(t.h[t.index(ix, iz)]);
            bas = bas.min(h);
            haut = haut.max(h);
        }
    }
    RepereMaillage::autour(
        [a[0].min(b[0]), bas, a[1].min(b[1])],
        [a[0].max(b[0]), haut, a[1].max(b[1])],
    )
}

/// Maillage du Plan seul d'un morceau (aplat, couleurs `couleur_plan(h, normale)`, aucune grotte percée).
pub fn maillage_plan(
    t: &Relief,
    xs: &[usize],
    zs: &[usize],
    couleur_plan: impl Fn(f64, [f64; 3]) -> [f32; 4],
) -> Mesh {
    construire::<true, false>(t, xs, zs, None, &[], couleur_plan, RepereMaillage::MONDE)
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
    repere: RepereMaillage,
) -> (Option<Mesh>, Option<Mesh>) {
    // Différences faites en `f64`, avant le passage en `f32`. Avec `RepereMaillage::MONDE` (origines nulles), les
    // valeurs sont celles d'avant (égales par `==`) : l'éditeur compare ses maillages à une référence.
    let o = repere.origine;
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
            pos.push(repere.local([p[0], h, p[1]]));
            nor.push(n.map(|c| c as f32));
            if PLAN {
                col_plan.push(couleur_plan(h, n));
            }
            if TROIS_D {
                col_3d.push(lin_f(teinte_terrain(h, n, eau)));
                uv.push(repere.uv_local(p));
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
        // Découpe dans le repère du maillage : plans des voûtes et sommets relatifs à la même origine.
        let coin = |p: P2, y| Vec3::new((p[0] - o[0]) as f32, y, (p[1] - o[2]) as f32);
        let tunnels = super::tunnel::tranches(
            proches.iter().copied(),
            coin(rect[0], f32::MIN),
            coin(rect[1], f32::MAX),
            o,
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
                if autres
                    .iter()
                    .any(|g| g.perce([c.x + o[0], c.z + o[2]], c.y + o[1], 0.3))
                {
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
                    // Sommet créé par la découpe : sa position monde, pour la normale, la teinte et la texture.
                    let monde = [
                        f64::from(p.x) + o[0],
                        f64::from(p.y) + o[1],
                        f64::from(p.z) + o[2],
                    ];
                    let n = t.normale([monde[0], monde[2]]);
                    pos.push(p.to_array());
                    nor.push(n.map(|v| v as f32));
                    col_3d.push(lin_f(teinte_terrain(monde[1], n, eau)));
                    uv.push(repere.uv_local([monde[0], monde[2]]));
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

    // --- Repère local (`docs/origine-rendu.md`, étape 1)

    fn positions(m: &Mesh) -> &[[f32; 3]] {
        m.attribute(Mesh::ATTRIBUTE_POSITION)
            .expect("positions")
            .as_float3()
            .expect("xyz")
    }

    fn textures(m: &Mesh) -> &[[f32; 2]] {
        match m.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(bevy::mesh::VertexAttributeValues::Float32x2(v)) => v,
            _ => panic!("coordonnées de texture absentes"),
        }
    }

    /// Relief loin de l'origine du monde : hauteurs variées, pente `pente` (m par échantillon) selon X.
    fn relief_loin(origine: P2, nx: usize, nz: usize, pente: f32) -> Relief {
        Relief {
            nx,
            nz,
            resolution: 4.0,
            origine,
            h: (0..nx * nz)
                .map(|i| {
                    180.0
                        + ((i % nx) * 7 % 13) as f32 * 3.1
                        + (i / nx) as f32 * 0.21
                        + (i % nx) as f32 * pente
                })
                .collect(),
        }
    }

    #[test]
    fn repere_exact_en_f32_et_texture_sur_la_periode() {
        let r = RepereMaillage::autour([13_800.37, 12.3, -14_211.61], [14_312.37, 251.9, -13_699.61]);
        for v in r.origine {
            assert_eq!(f64::from(v as f32), v);
        }
        assert_eq!(r.translation().as_dvec3().to_array(), r.origine);
        for (uv, centre) in [(r.uv[0], r.origine[0]), (r.uv[1], r.origine[2])] {
            assert_eq!(uv.rem_euclid(PERIODE_UV_M), 0.0);
            assert!((uv - centre).abs() <= PERIODE_UV_M * 0.5);
        }
        // Répétitions en service (herbe 3 m, toit 4 m, trottoir 2,5 m…) : toutes divisent la période.
        for repetition in [0.3, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 60.0] {
            assert!(repetition_valide(repetition), "{repetition} m");
        }
        // Refusées : pas un diviseur de 60 m, ou pas une longueur.
        for repetition in [
            7.0,
            3.5,
            0.7,
            8.0,
            61.0,
            120.0,
            1.0e9,
            0.0,
            -3.0,
            f32::NAN,
            f32::INFINITY,
        ] {
            assert!(!repetition_valide(repetition), "{repetition} m");
        }
        assert_eq!(
            RepereMaillage::autour([f64::NAN; 3], [0.0; 3]),
            RepereMaillage::MONDE
        );
        assert_eq!(
            RepereMaillage::autour([-1e300; 3], [-1e300; 3]),
            RepereMaillage::MONDE
        );
        assert_eq!(RepereMaillage::default(), RepereMaillage::MONDE);
    }

    /// Garde (`docs/origine-rendu.md`, § 7.2) : dans les fichiers qui fabriquent la géométrie du monde, le nombre de
    /// lignes (hors tests et commentaires) qui passent une coordonnée indexée (`[0]`, `[1]`, `[2]`) en `f32` ne doit
    /// pas monter. Une coordonnée de carte passe par un repère ([`RepereMaillage::local`]) ou, à l'étape 2, par
    /// `PositionMonde`. Le plafond de chaque fichier est son compte du 2026-12-16 : le baisser à chaque site
    /// corrigé. Ligne légitime en plus (une normale, une taille) : relever le plafond et dire pourquoi dans le commit.
    #[test]
    fn pas_de_nouvelle_coordonnee_de_carte_passee_en_f32() {
        const AIGUILLES: [&str; 3] = ["[0] as f32", "[1] as f32", "[2] as f32"];
        let fichiers = [
            // Normale du terrain. La translation passe en une fois par DVec3.
            ("rendu/maillage.rs", include_str!("maillage.rs"), 1),
            // Œil et coin des tuiles en `f32` absolu : à passer en `f64` à l'étape 2.
            ("rendu/terrain.rs", include_str!("terrain.rs"), 4),
            ("rendu/tunnel.rs", include_str!("tunnel.rs"), 0),
            // Placement des modèles et du décor (étape 2).
            ("rendu/bati.rs", include_str!("bati.rs"), 4),
            // Obstacles et empreintes donnés à l'herbe.
            ("rendu/nature.rs", include_str!("nature.rs"), 3),
            // Origines des grilles données aux shaders (étape 3) et normales des bords.
            ("rendu/revetement.rs", include_str!("revetement.rs"), 5),
            // Jupes (étape 1, reste) et normale ; dessus du socle (E6 point 4, 2026-12-19) : ses sommets suivent le
            // repère du monde de la jupe (même arrondi `f32` que le haut de la jupe, donc pas de fente ; écart ≤ 2 mm
            // à 16 km, comme la jupe), à passer au repère local avec elle. Ses uv sont relatives (pas comptées).
            ("fondations.rs", include_str!("../fondations.rs"), 3),
        ];
        for (nom, source, plafond) in fichiers {
            let code = source.split("#[cfg(test)]").next().unwrap_or(source);
            let lignes: Vec<&str> = code
                .lines()
                .map(str::trim)
                .filter(|l| !l.starts_with("//") && AIGUILLES.iter().any(|a| l.contains(a)))
                .collect();
            assert!(
                lignes.len() <= plafond,
                "{nom} : {} conversions de coordonnée indexée en f32, plafond {plafond} :\n{}",
                lignes.len(),
                lignes.join("\n")
            );
        }
    }

    /// Près de l'origine du monde, le maillage local replacé à son origine est le maillage d'avant : mêmes sommets
    /// (X et Z au bit près), mêmes coordonnées de texture au bit près une fois l'origine de texture rendue, mêmes
    /// triangles, normales, couleurs et tangentes.
    #[test]
    fn maillage_local_identique_au_maillage_du_monde() {
        let t = relief_test();
        for (xs, zs) in [
            (vec![0, 1, 2, 3, 4, 5, 6], vec![0, 1, 2, 3, 4, 5]),
            (vec![0, 2, 6], vec![0, 3, 5]),
        ] {
            let monde = maillage_morceau_3d(&t, &xs, &zs, Some(1.0), &[]);
            let (local, repere) = maillage_morceau_3d_local(&t, &xs, &zs, Some(1.0), &[]);
            assert_ne!(repere, RepereMaillage::MONDE);
            let o = repere.origine;
            assert_eq!(positions(&local).len(), positions(&monde).len());
            for (l, m) in positions(&local).iter().zip(positions(&monde)) {
                assert_eq!(f64::from(l[0]) + o[0], f64::from(m[0]));
                assert_eq!(f64::from(l[2]) + o[2], f64::from(m[2]));
                assert!(
                    (f64::from(l[1]) + o[1] - f64::from(m[1])).abs() < 1e-6,
                    "{l:?} {m:?}"
                );
            }
            for (l, m) in textures(&local).iter().zip(textures(&monde)) {
                assert_eq!(f64::from(l[0]) + repere.uv[0], f64::from(m[0]));
                assert_eq!(f64::from(l[1]) + repere.uv[1], f64::from(m[1]));
            }
            assert_eq!(
                local.indices().expect("indices").iter().collect::<Vec<_>>(),
                monde.indices().expect("indices").iter().collect::<Vec<_>>()
            );
            for a in [
                Mesh::ATTRIBUTE_NORMAL,
                Mesh::ATTRIBUTE_COLOR,
                Mesh::ATTRIBUTE_TANGENT,
            ] {
                assert_eq!(
                    local.attribute(a).expect("attribut").get_bytes(),
                    monde.attribute(a).expect("attribut").get_bytes(),
                    "{}",
                    a.name
                );
            }
        }
    }

    /// À 14 km de l'origine du monde, sur une tuile entière (512 m) : un sommet en coordonnées monde est faux de
    /// plusieurs dixièmes de mm (pas de 1 mm du `f32`), un sommet local de moins de 0,02 mm. Même mesure pour les
    /// coordonnées de texture : 0,5 mm = un tiers de texel d'une texture 2k répétée tous les 3 m.
    #[test]
    fn precision_des_sommets_et_des_textures_a_14_km() {
        let t = relief_loin([13_800.374_5, -14_211.61], TUILE + 1, TUILE + 1, 0.0);
        let (xs, zs): (Vec<usize>, Vec<usize>) = ((0..=TUILE).collect(), (0..=TUILE).collect());
        let monde = maillage_morceau_3d(&t, &xs, &zs, None, &[]);
        let (local, repere) = maillage_morceau_3d_local(&t, &xs, &zs, None, &[]);
        let (o, o_uv) = (repere.origine, repere.uv);
        // Écarts au vrai point : [X, Z] des sommets puis [u, v] des textures, repère du monde puis repère local.
        let (mut e_monde, mut e_local) = ([0.0_f64; 4], [0.0_f64; 4]);
        let mut plus_grande = 0.0_f32;
        for (j, &iz) in zs.iter().enumerate() {
            for (i, &ix) in xs.iter().enumerate() {
                let k = j * xs.len() + i;
                let p = t.position(ix, iz);
                let h = f64::from(t.h[t.index(ix, iz)]);
                let (m, l) = (positions(&monde)[k], positions(&local)[k]);
                let (um, ul) = (textures(&monde)[k], textures(&local)[k]);
                let valeurs_monde = [m[0], m[2], um[0], um[1]].map(f64::from);
                let valeurs_local = [
                    f64::from(l[0]) + o[0],
                    f64::from(l[2]) + o[2],
                    f64::from(ul[0]) + o_uv[0],
                    f64::from(ul[1]) + o_uv[1],
                ];
                for (q, vrai) in [p[0], p[1], p[0], p[1]].into_iter().enumerate() {
                    e_monde[q] = e_monde[q].max((valeurs_monde[q] - vrai).abs());
                    e_local[q] = e_local[q].max((valeurs_local[q] - vrai).abs());
                }
                assert!((f64::from(l[1]) + o[1] - h).abs() < 2e-5, "hauteur {l:?}");
                plus_grande = plus_grande
                    .max(l[0].abs())
                    .max(l[2].abs())
                    .max(ul[0].abs())
                    .max(ul[1].abs());
            }
        }
        for (q, (local, monde)) in e_local.into_iter().zip(e_monde).enumerate() {
            assert!(local < 2e-5, "local, grandeur {q} : {local} m");
            assert!(
                monde > 2e-4,
                "monde, grandeur {q} : {monde} m (le cas doit montrer le défaut)"
            );
        }
        // Valeurs locales : au plus une demi-tuile, plus une demi-période pour la texture.
        assert!(
            f64::from(plus_grande) <= 256.0 + PERIODE_UV_M * 0.5,
            "{plus_grande}"
        );
    }

    /// Deux morceaux voisins à 14 km, sur la grille du jeu, avec deux origines différentes (hauteur comprise) : les
    /// sommets du bord commun, replacés comme le fait la carte graphique (`f32`), sont les mêmes. Pas de fissure.
    #[test]
    fn bord_commun_de_deux_morceaux_sans_fissure_a_14_km() {
        let t = relief_loin([13_312.0, -14_848.0], 2 * TUILE + 1, TUILE + 1, 0.5);
        let zs: Vec<usize> = (0..=TUILE).collect();
        let (gauche, droite): (Vec<usize>, Vec<usize>) =
            ((0..=TUILE).collect(), (TUILE..=2 * TUILE).collect());
        let (a, repere_a) = maillage_morceau_3d_local(&t, &gauche, &zs, None, &[]);
        let (b, repere_b) = maillage_morceau_3d_local(&t, &droite, &zs, None, &[]);
        assert_ne!(repere_a.origine[0], repere_b.origine[0]);
        assert_ne!(
            repere_a.origine[1], repere_b.origine[1],
            "le cas doit avoir deux hauteurs d'origine"
        );
        let n = TUILE + 1;
        for (j, &iz) in zs.iter().enumerate() {
            let pa = Vec3::from_array(positions(&a)[j * n + TUILE]) + repere_a.translation();
            let pb = Vec3::from_array(positions(&b)[j * n]) + repere_b.translation();
            let vrai = t.position(TUILE, iz);
            assert_eq!((pa.x, pa.z), (pb.x, pb.z));
            assert_eq!([f64::from(pa.x), f64::from(pa.z)], vrai);
            assert!((pa.y - pb.y).abs() <= 2e-5, "{pa} {pb}");
        }
    }

    /// Tunnel découpé dans le repère local : mêmes critères que dans le repère du monde (aucun triangle dans le
    /// tunnel, aire retirée égale à l'emprise).
    #[test]
    fn decoupe_du_tunnel_dans_le_repere_local() {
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
            let (mesh, repere) = maillage_morceau_3d_local(&t, &xs, &zs, None, &[&g]);
            let origine = repere.translation();
            assert_eq!([origine.x, origine.z], [1012., -990.]);
            let positions = positions(&mesh);
            assert_eq!(textures(&mesh).len(), positions.len());
            let indices: Vec<_> = mesh.indices().expect("indices").iter().collect();
            let mut aire = 0.;
            for tri in indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| Vec3::from_array(positions[i]) + origine);
                let centre = (a + b + c) / 3.;
                assert!(
                    !(1004.01..1019.99).contains(&centre.x) || (centre.z + 990.).abs() > 2.95,
                    "{a:?} {b:?} {c:?}"
                );
                aire += (b - a).cross(c - a).y * 0.5;
            }
            assert!((aire - (24. * 20. - 16. * 5.96)).abs() < 0.15, "aire {aire}");
            // Sommets créés par la découpe : texture = position monde − origine de texture.
            for (p, uv) in positions.iter().zip(textures(&mesh)) {
                let monde = [
                    f64::from(p[0]) + repere.origine[0],
                    f64::from(p[2]) + repere.origine[2],
                ];
                assert!(
                    (f64::from(uv[0]) + repere.uv[0] - monde[0]).abs() < 1e-4,
                    "{p:?} {uv:?}"
                );
                assert!(
                    (f64::from(uv[1]) + repere.uv[1] - monde[1]).abs() < 1e-4,
                    "{p:?} {uv:?}"
                );
            }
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

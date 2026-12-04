// Dessin vectoriel dans le matériau du terrain : aucun sommet ni aucune altitude de chaussée.
// La grille ne sert qu'à chercher les formes voisines : les contours restent calculés en mètres.
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var<storage, read> routes: array<vec4<f32>>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var<uniform> routes_zone: vec4<f32>;

struct RouteLue {
    surface: u32,
    part: f32,
    blanc: f32,
    couleur_plan: vec3<f32>,
};

fn distance_bord(a: vec2<f32>, b: vec2<f32>, p: vec2<f32>) -> f32 {
    let d = b - a;
    return (d.x * (p.y - a.y) - d.y * (p.x - a.x)) / max(length(d), 0.00001);
}

fn lire_routes(position: vec2<f32>, pixel: f32) -> RouteLue {
    var r: RouteLue;
    if (routes_zone.w < 1.0) { return r; }
    let p = position - routes_zone.xy;
    let cellule = vec2<i32>(floor(p / routes_zone.z));
    let n = u32(routes_zone.w);
    if (any(cellule < vec2<i32>(0)) || any(cellule >= vec2<i32>(i32(n)))) { return r; }
    let entete = routes[1u + u32(cellule.y) * n + u32(cellule.x)];
    let debut = u32(entete.x);
    let nombre = u32(entete.y);
    let listes = u32(routes[0].x);
    let triangles = u32(routes[0].y);
    let aa = clamp(pixel * 0.75, 0.002, 0.5);
    var priorite = -1.0;
    for (var k = 0u; k < nombre; k++) {
        let index = debut + k;
        let id = u32(routes[listes + index / 4u][index % 4u]);
        let a = routes[triangles + id * 4u];
        let b = routes[triangles + id * 4u + 1u];
        let c = routes[triangles + id * 4u + 2u];
        let couleur = routes[triangles + id * 4u + 3u].rgb;
        let distances = vec3<f32>(distance_bord(a.xy,a.zw,p), distance_bord(a.zw,b.xy,p), distance_bord(b.xy,a.xy,p));
        let contours = u32(c.x);
        var couverture = 1.0;
        for (var e = 0u; e < 3u; e++) {
            if ((contours & (1u << e)) != 0u) {
                couverture = min(couverture, smoothstep(-aa,aa,distances[e]));
            } else if (distances[e] < -0.0001) {
                couverture = 0.0;
            }
        }
        if (couverture <= 0.0) { continue; }
        let code = u32(b.z);
        if (code == 9u) {
            r.blanc = max(r.blanc,couverture);
        } else if (code == r.surface && priorite >= 0.0) {
            r.part = max(r.part,couverture);
            priorite = max(priorite,b.w);
        } else if (priorite < 0.0 || (b.w >= priorite && couverture >= 0.5)) {
            r.surface = code;
            r.part = couverture;
            r.couleur_plan = couleur;
            priorite = b.w;
        }
    }
    return r;
}

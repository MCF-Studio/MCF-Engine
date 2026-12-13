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

fn lire_routes(position: vec2<f32>, pixel_dx: vec2<f32>, pixel_dy: vec2<f32>, distance_vue: f32, portee: f32) -> RouteLue {
    var r: RouteLue;
    if (routes_zone.w < 1.0 || (portee > 0.0 && distance_vue >= portee)) { return r; }
    let p = position - routes_zone.xy;
    let cellule = vec2<i32>(floor(p / routes_zone.z));
    let n = u32(routes_zone.w);
    if (any(cellule < vec2<i32>(0)) || any(cellule >= vec2<i32>(i32(n)))) { return r; }
    let entete = routes[1u + u32(cellule.y) * n + u32(cellule.x)];
    let debut = u32(entete.x);
    let nombre = u32(entete.y);
    let listes = u32(routes[0].x);
    let triangles = u32(routes[0].y);
    var priorite = -1.0;
    for (var k = 0u; k < nombre; k++) {
        let index = debut + k;
        let id = u32(routes[listes + index / 4u][index % 4u]);
        let a = routes[triangles + id * 4u];
        let b = routes[triangles + id * 4u + 1u];
        let c = routes[triangles + id * 4u + 2u];
        let distances = vec3<f32>(dot(a.xy,p)+a.z, dot(b.xy,p)+b.z, dot(c.xy,p)+c.z);
        let contours = u32(c.w);
        // Empreinte du pixel perpendiculaire à chaque bord : sa longueur dans la direction
        // de la route ne doit pas diluer une ligne étroite vue à angle rasant.
        // Les dérivées sont fournies par le fragment, hors des branches et de cette boucle.
        // La borne haute conserve la marge de 50 cm prévue par l’index spatial.
        let dx = vec3<f32>(dot(a.xy,pixel_dx),dot(b.xy,pixel_dx),dot(c.xy,pixel_dx));
        let dy = vec3<f32>(dot(a.xy,pixel_dy),dot(b.xy,pixel_dy),dot(c.xy,pixel_dy));
        let aa = clamp((abs(dx)+abs(dy))*0.5,vec3<f32>(0.001),vec3<f32>(0.5));
        var couverture = 1.0;
        for (var e = 0u; e < 3u; e++) {
            if ((contours & (1u << e)) != 0u) {
                couverture = min(couverture, smoothstep(-aa[e],aa[e],distances[e]));
            } else if (distances[e] < -0.0001) {
                couverture = 0.0;
            }
        }
        if (couverture <= 0.0) { continue; }
        let code = u32(a.w);
        if (code == 9u) {
            // Sur un triangle très effilé, le fondu du bord long peut dépasser
            // la pointe de plusieurs mètres le long de la diagonale interne.
            let bornes = routes[triangles + id * 4u + 3u];
            let marge = clamp((abs(pixel_dx) + abs(pixel_dy)) * 0.5, vec2<f32>(0.001), vec2<f32>(0.5));
            if (all(p >= bornes.xy - marge) && all(p <= bornes.zw + marge)) {
                r.blanc = max(r.blanc,couverture);
            }
        } else if (code == r.surface && priorite >= 0.0) {
            r.part = max(r.part,couverture);
            priorite = max(priorite,b.w);
        } else if (priorite < 0.0 || (b.w >= priorite && couverture >= 0.5)) {
            r.surface = code;
            r.part = couverture;
            r.couleur_plan = routes[triangles + id * 4u + 3u].rgb;
            priorite = b.w;
        }
    }
    if (portee > 0.0) {
        let fondu = 1.0 - smoothstep(portee * 0.85, portee, distance_vue);
        r.part *= fondu;
        r.blanc *= fondu;
    }
    return r;
}

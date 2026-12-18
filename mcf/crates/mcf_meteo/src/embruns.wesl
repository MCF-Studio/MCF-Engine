// Embruns des vagues qui cassent : une bouffée de gouttelettes par quad, face à la caméra.
// Sommets : position = centre de la bouffée, uv = coin du quad (−1..1),
// couleur = (âge normalisé, demi-largeur à la naissance, graine, force).

import bevy_pbr::render::mesh_view_bindings::view;

struct Uniformes {
    couleur: vec3<f32>,   // luminance des gouttelettes (linéaire, cd/m²)
    opacite: f32,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: Uniformes;

// Position dans le repère de la vue d'un point donné RELATIVEMENT à la caméra (m).
//
// Jamais `view.clip_from_world * position monde` ici (C-2026-12-16-R4). Loin de l'origine du monde (carte du jeu : 8 à
// 16 km), une position monde en `f32` n'a plus que 1 mm de précision, et les termes de `clip_from_world` valent des
// dizaines de milliers : le point projeté saute de 0,5 px en moyenne à 3 m (1,4 px à 1 m) à chaque image quand la
// caméra tourne (simulation `f32`). La différence « point − caméra » de deux `f32` voisins est exacte : on projette
// donc cette différence, tournée par la rotation de la vue seule.
fn vue_depuis_relatif(relatif: vec3<f32>) -> vec3<f32> {
    let rotation = mat3x3<f32>(
        view.view_from_world[0].xyz,
        view.view_from_world[1].xyz,
        view.view_from_world[2].xyz,
    );
    return rotation * relatif;
}

struct Sommet {
    @location(0) position: vec3<f32>,
    @location(1) coin: vec2<f32>,
    @location(2) donnees: vec4<f32>,
};

struct VersFragment {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) donnees: vec4<f32>,
    @location(2) @interpolate(flat) proche: f32,
};

@vertex
fn vertex(s: Sommet) -> VersFragment {
    var o: VersFragment;
    o.uv = s.coin;
    o.donnees = s.donnees;
    o.proche = 0.0;
    o.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
    if (s.donnees.y <= 0.0) {
        // Quad inutilisé : dégénéré.
        return o;
    }
    let vers = view.world_position - s.position;
    let distance = length(vers);
    let vers_camera = vers / max(distance, 1e-4);
    var droite = cross(vec3<f32>(0.0, 1.0, 0.0), vers_camera);
    droite = select(vec3<f32>(1.0, 0.0, 0.0), normalize(droite), dot(droite, droite) > 1e-6);
    let haut = cross(vers_camera, droite);
    // La bouffée s'étale en vieillissant.
    let l = s.donnees.y * (1.0 + 2.2 * s.donnees.x);
    // `vers` = caméra − bouffée : le coin relatif à la caméra part de `-vers` (différence exacte de deux `f32` voisins).
    let relatif = (droite * s.coin.x + haut * s.coin.y) * l - vers;
    o.clip = view.clip_from_view * vec4<f32>(vue_depuis_relatif(relatif), 1.0);
    // Fondu quand la bouffée arrive sur la caméra (sinon elle remplit l'écran d'un coup).
    o.proche = saturate((distance - l * 0.8) / (l * 2.0 + 0.5));
    return o;
}

fn hachage2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn bruit(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let w = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hachage2(i), hachage2(i + vec2<f32>(1.0, 0.0)), w.x),
        mix(hachage2(i + vec2<f32>(0.0, 1.0)), hachage2(i + vec2<f32>(1.0, 1.0)), w.x),
        w.y,
    );
}

@fragment
fn fragment(i: VersFragment) -> @location(0) vec4<f32> {
    let age = i.donnees.x;
    let graine = i.donnees.z * 57.0;
    // Coordonnées bornées : avec le MSAA elles débordent un peu du quad.
    let uv = clamp(i.uv, vec2<f32>(-1.0), vec2<f32>(1.0));
    let r = length(uv);
    // Gerbe : une enveloppe floue, remplie de gouttelettes distinctes (et non un nuage plein, qui fait fumée).
    // Elle se disperse en vieillissant : de moins en moins de gouttelettes, plus un voile très léger.
    let forme = bruit(uv * 2.3 + graine) * 0.65 + bruit(uv * 6.1 + graine * 1.7) * 0.35;
    let rr = r / (0.55 + 0.45 * forme);
    let enveloppe = exp(-rr * rr * 2.6) * (1.0 - smoothstep(0.75, 1.0, r));
    // Les gouttelettes suivent la bouffée qui s'étale : le motif est plus serré au début.
    let echelle = 9.0 * (1.0 + 2.2 * age);
    let g1 = bruit(uv * echelle + graine * 3.1);
    let g2 = bruit(uv * echelle * 2.3 + graine * 5.7);
    let seuil = mix(0.42, 0.74, age);
    let gouttes = smoothstep(seuil, seuil + 0.12, g1) * 0.8 + smoothstep(seuil + 0.05, seuil + 0.15, g2) * 0.6;
    let voile = 0.2;
    // Apparition rapide, disparition régulière.
    let vie = smoothstep(0.0, 0.1, age) * (1.0 - saturate(age));
    let a = saturate(enveloppe * (gouttes + voile) * vie * i.donnees.w * u.opacite) * i.proche;
    // Prémultiplié : les gouttelettes éclairent beaucoup et cachent un peu.
    return vec4<f32>(u.couleur * view.exposure * a, a * 0.7);
}

// Ciel étoilé (mcf_ambiance::cycle::etoiles) : un petit quad par étoile, déplié autour de sa direction et dessiné à
// l'infini (w = 0 : profondeur 0 du Z inversé). Il n'apparaît donc que là où rien n'est dessiné (le ciel).
// Sommets : position = direction de l'étoile dans le repère du ciel, uv = coin (−1..1), couleur = (teinte, éclat).
// Rotation du ciel : Transform de l'entité (seule sa rotation compte). Visibilité : MeshTag (0 à 1 000).

import bevy_pbr::render::mesh_view_bindings::{view, globals};
import bevy_pbr::render::mesh_functions::{get_world_from_local, get_tag};

struct Uniformes {
    demi_taille: f32,    // demi-taille angulaire d'une étoile moyenne (rad)
    eclat: f32,          // luminance de l'étoile la plus brillante
    scintillement: f32,  // amplitude du scintillement
    _remplissage: f32,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: Uniformes;

struct Sommet {
    @builtin(instance_index) instance: u32,
    @builtin(vertex_index) indice: u32,
    @location(0) position: vec3<f32>,
    @location(1) coin: vec2<f32>,
    @location(2) couleur: vec4<f32>,
};

struct VersFragment {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) couleur: vec3<f32>,
};

@vertex
fn vertex(s: Sommet) -> VersFragment {
    var o: VersFragment;
    o.uv = s.coin;
    o.couleur = vec3<f32>(0.0);
    o.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
    let visibilite = f32(get_tag(s.instance)) / 1000.0;
    let m = get_world_from_local(s.instance);
    // w = 0 : rotation seule (la translation de l'entité ne compte pas).
    let dir = normalize((m * vec4<f32>(s.position, 0.0)).xyz);
    // Air plus épais près de l'horizon : étoiles effacées sous 0° et jusqu'à ≈ 7°.
    let horizon = smoothstep(-0.01, 0.12, dir.y);
    if (visibilite * horizon <= 0.0) {
        return o;
    }
    // Scintillement : plus fort près de l'horizon. Phase tirée de l'indice de l'étoile.
    let etoile = f32(s.indice / 4u);
    let phase = fract(sin(etoile * 12.9898) * 43758.547) * 6.2831853;
    let vitesse = 3.0 + fract(etoile * 0.618034) * 5.0;
    let amplitude = u.scintillement * (0.4 + 0.6 * (1.0 - saturate(dir.y)));
    let scintille = 1.0 - amplitude * (0.5 + 0.5 * sin(globals.time * vitesse + phase));
    let eclat = s.couleur.a;
    o.couleur = s.couleur.rgb * (eclat * u.eclat * visibilite * horizon * scintille);
    // Quad dans le plan tangent ; au moins 1,5 pixel (sinon l'étoile clignote d'un pixel à l'autre).
    let pixel = 2.0 / max(view.clip_from_view[1][1] * view.viewport.w, 1.0);
    let demi = max(u.demi_taille * (0.6 + 0.8 * eclat), 1.5 * pixel);
    let appui = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir.y) > 0.9);
    let t1 = normalize(cross(appui, dir));
    let t2 = cross(dir, t1);
    let coin = dir + (t1 * s.coin.x + t2 * s.coin.y) * demi;
    o.clip = view.clip_from_world * vec4<f32>(coin, 0.0);
    return o;
}

@fragment
fn fragment(i: VersFragment) -> @location(0) vec4<f32> {
    // Point doux : plein au centre, nul au bord du quad.
    let r2 = dot(i.uv, i.uv);
    let f = saturate(1.0 - r2);
    let c = i.couleur * (f * f);
    if (max(c.r, max(c.g, c.b)) <= 0.0005) {
        discard;
    }
    // Opacité nulle (prémultiplié) : la couleur s'ajoute au ciel.
    return vec4<f32>(c, 0.0);
}

// Particules douces (mcf_ambiance::particules) : un quad face caméra par particule, déplié ici.
// Sommets : position = centre, uv0 = coin du quad (−1..1), couleur = (albédo linéaire, opacité),
// normale = (demi-taille en m, rotation en rad, graine). Demi-taille nulle : quad inutilisé (dégénéré).

import bevy_pbr::render::mesh_view_bindings::view;
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;
@if(DEPTH_PREPASS)
import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;

struct Uniformes {
    lumiere: vec3<f32>,   // luminance d'une particule d'albédo 1 (cd/m², linéaire)
    douceur: f32,         // distance d'effacement contre la scène (m)
};
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: Uniformes;

struct Sommet {
    @location(0) position: vec3<f32>,
    @location(1) coin: vec2<f32>,
    @location(2) couleur: vec4<f32>,
    @location(3) donnees: vec3<f32>,
};

struct VersFragment {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) couleur: vec4<f32>,
    @location(2) @interpolate(flat) graine: f32,
    @location(3) @interpolate(flat) proche: f32,
    // Profondeur de vue du fragment (négative devant la caméra) et hauteur relative dans la bouffée (−1..1).
    @location(4) profondeur: f32,
    @location(5) hauteur: f32,
};

@vertex
fn vertex(s: Sommet) -> VersFragment {
    var o: VersFragment;
    o.uv = s.coin;
    o.couleur = s.couleur;
    o.graine = s.donnees.z;
    o.proche = 0.0;
    o.profondeur = 0.0;
    o.hauteur = 0.0;
    o.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
    let demi = s.donnees.x;
    if (demi <= 0.0) {
        return o;
    }
    // Quad dans le plan de l'écran, tourné de la rotation de la bouffée.
    let droite0 = view.world_from_view[0].xyz;
    let haut0 = view.world_from_view[1].xyz;
    let c = cos(s.donnees.y);
    let sn = sin(s.donnees.y);
    let droite = droite0 * c + haut0 * sn;
    let haut = haut0 * c - droite0 * sn;
    let decalage = (droite * s.coin.x + haut * s.coin.y) * demi;
    let monde = s.position + decalage;
    o.clip = view.clip_from_world * vec4<f32>(monde, 1.0);
    o.profondeur = (view.view_from_world * vec4<f32>(monde, 1.0)).z;
    o.hauteur = decalage.y / demi;
    // Fondu quand la bouffée arrive sur la caméra (sinon elle remplit l'écran d'un coup).
    let distance = length(view.world_position - s.position);
    o.proche = saturate((distance - demi * 0.5) / (demi + 0.5));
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
    // Coordonnées bornées : avec le MSAA elles débordent un peu du quad.
    let uv = clamp(i.uv, vec2<f32>(-1.0), vec2<f32>(1.0));
    let r = length(uv);
    let g = i.graine * 61.0;
    // Bouffée : enveloppe gaussienne déformée par deux octaves de bruit (bord irrégulier, cœur dense).
    let forme = bruit(uv * 1.9 + g) * 0.6 + bruit(uv * 4.7 + g * 1.7) * 0.4;
    let rr = r / (0.5 + 0.55 * forme);
    var a = exp(-rr * rr * 2.3) * (1.0 - smoothstep(0.8, 1.0, r)) * i.couleur.a * i.proche;
    // Particules douces : effacement contre la scène, si la caméra a un DepthPrepass. `clip.xy` est en pixels
    // de la cible entière (viewport compris) : c'est la bonne adresse dans la texture de profondeur.
    @if(DEPTH_PREPASS) {
        let scene = depth_ndc_to_view_z(prepass_depth(i.clip, 0u));
        a = a * saturate((i.profondeur - scene) / max(u.douceur, 0.01));
    }
    if (a <= 0.002) {
        discard;
    }
    // Éclairage simple : le haut de la bouffée reçoit le ciel et le soleil, le bas est dans son ombre.
    let ombre = 0.6 + 0.4 * saturate(i.hauteur * 0.5 + 0.5);
    let couleur = i.couleur.rgb * u.lumiere * view.exposure * ombre;
    // Prémultiplié.
    return vec4<f32>(couleur * a, a);
}

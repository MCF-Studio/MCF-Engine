// Particules douces (mcf_ambiance::particules) : un quad face caméra par particule, déplié ici.
// Sommets : position = centre, uv0 = coin du quad (−1..1), couleur = (albédo linéaire, opacité),
// normale = (demi-taille en m, rotation en rad, graine). Demi-taille nulle : quad inutilisé (dégénéré).

import bevy_pbr::render::mesh_view_bindings::{view, clustered_lights};
import bevy_pbr::render::clustered_forward::{
    view_fragment_cluster_index, unpack_clusterable_object_index_ranges, get_clusterable_object_id,
};
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;
@if(DEPTH_PREPASS)
import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;

struct Uniformes {
    lumiere: vec3<f32>,   // luminance d'une particule d'albédo 1 (cd/m², linéaire)
    douceur: f32,         // distance d'effacement contre la scène (m)
    locales: f32,         // 1 = lumières locales lues dans les grappes de Bevy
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
    // Position monde du fragment (lumières locales).
    @location(6) monde: vec3<f32>,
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
    o.monde = vec3<f32>(0.0);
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
    let vue = vue_depuis_relatif((s.position - view.world_position) + decalage);
    o.clip = view.clip_from_view * vec4<f32>(vue, 1.0);
    o.profondeur = vue.z;
    o.hauteur = decalage.y / demi;
    o.monde = monde;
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

// Copie de `POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE` (bevy_pbr/src/render/mesh_view_types.wesl, Bevy 0.20) : ce
// module, chargé avec des réglages, n'est pas importable depuis un shader hors de bevy_pbr (« module not found »).
const SPOT_Y_NEGATIF: u32 = 1u << 1u;

// Diffusion vers l'avant (Henyey-Greenstein, g = 0,45), normalisée à 1 en moyenne sur la sphère : une vapeur en
// contre-jour brille (≈ 4,8 fois), vue du côté de la lumière elle s'assombrit (≈ 0,26 fois).
fn phase(cos_t: f32) -> f32 {
    let g = 0.45;
    let d = 1.0 + g * g - 2.0 * g * cos_t;
    return (1.0 - g * g) / (d * sqrt(d));
}

// Lumières ponctuelles et spots de la grappe du fragment (sans ombre) : luminance d'une particule d'albédo 1
// (cd/m²). Couleur × intensité de Bevy = candela ; éclairement = I / d² × fin de portée de Bevy. Une bouffée
// dense diffuse plusieurs fois : moitié comme une surface mate (E / π), moitié selon la phase. Avec « la moitié
// de E / π × phase », la vapeur vue de côté sous un lampadaire de 54 lux restait à 5 cd/m² (grise, terne).
fn lumieres_locales(p: vec3<f32>, frag: vec2<f32>, profondeur: f32) -> vec3<f32> {
    let grappe = view_fragment_cluster_index(frag, profondeur, false);
    let plages = unpack_clusterable_object_index_ranges(grappe);
    let vers_camera = normalize(view.world_position - p);
    var somme = vec3<f32>(0.0);
    for (var i = plages.first_point_light_index_offset; i < plages.first_rect_light_index_offset; i = i + 1u) {
        let id = get_clusterable_object_id(i);
        let l = &clustered_lights.data[id];
        let vers_lumiere = (*l).position_radius.xyz - p;
        let d2 = max(dot(vers_lumiere, vers_lumiere), 0.0001);
        let f = d2 * (*l).color_inverse_square_range.w;
        let portee = saturate(1.0 - f * f);
        let dir = vers_lumiere * inverseSqrt(d2);
        var e = (*l).color_inverse_square_range.rgb * (portee * portee / d2);
        if (i >= plages.first_spot_light_index_offset) {
            var axe = vec3<f32>((*l).light_custom_data.x, 0.0, (*l).light_custom_data.y);
            axe.y = sqrt(max(0.0, 1.0 - axe.x * axe.x - axe.z * axe.z));
            if (((*l).flags & SPOT_Y_NEGATIF) != 0u) {
                axe.y = -axe.y;
            }
            let a = saturate(dot(-axe, dir) * (*l).light_custom_data.z + (*l).light_custom_data.w);
            e = e * (a * a);
        }
        // Angle entre la propagation (lumière → particule) et la vue (particule → caméra).
        somme = somme + e * (0.5 + 0.5 * phase(dot(-dir, vers_camera)));
    }
    return somme * (1.0 / 3.14159265);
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
    var recu = u.lumiere * ombre;
    if (u.locales > 0.5) {
        recu = recu + lumieres_locales(i.monde, i.clip.xy, i.profondeur);
    }
    let couleur = i.couleur.rgb * recu * view.exposure;
    // Prémultiplié.
    return vec4<f32>(couleur * a, a);
}

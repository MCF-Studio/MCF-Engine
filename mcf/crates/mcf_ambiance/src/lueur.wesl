// Lueur de la ville (mcf_ambiance::lueur) : un ellipsoïde aplati par zone, posé au sol, faces arrière seulement,
// additif, sans écriture de profondeur. Le fragment est sur la face arrière : le rayon de vue entre dans
// l'ellipsoïde en t0 et sort au fragment (t = 1). Le shader intègre la densité de la lueur sur cette corde.
// Sommets : sphère unité. Transform de l'entité : translation = centre au sol, échelle = (rayon, hauteur, rayon),
// sans rotation. Force de la zone : MeshTag (0 à 1 000).

import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::mesh_functions::{get_world_from_local, get_tag};

struct Uniformes {
    couleur: vec4<f32>,  // couleur × éclat × allumage (rgb)
};
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: Uniformes;

struct Sommet {
    @builtin(instance_index) instance: u32,
    @location(0) position: vec3<f32>,
};

struct VersFragment {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec3<f32>,
    @location(1) monde: vec3<f32>,
    @location(2) @interpolate(flat) camera_locale: vec3<f32>,
    // force × effacement près de la caméra, rayon (m)
    @location(3) @interpolate(flat) zone: vec2<f32>,
};

const PAS: u32 = 8u;

@vertex
fn vertex(s: Sommet) -> VersFragment {
    var o: VersFragment;
    let m = get_world_from_local(s.instance);
    let centre = m[3].xyz;
    let echelle = vec3<f32>(length(m[0].xyz), length(m[1].xyz), length(m[2].xyz));
    let monde = (m * vec4<f32>(s.position, 1.0)).xyz;
    let camera = view.world_position;
    o.local = s.position;
    o.monde = monde;
    o.camera_locale = (camera - centre) / max(echelle, vec3<f32>(1.0));
    // Effacée près de la caméra : jamais de brouillard orange dans la rue.
    let effacement = smoothstep(0.75 * echelle.x, 1.5 * echelle.x, distance(camera, centre));
    let force = f32(get_tag(s.instance)) / 1000.0;
    o.zone = vec2<f32>(force * effacement, echelle.x);
    o.clip = view.clip_from_world * vec4<f32>(monde, 1.0);
    return o;
}

// Densité dans la sphère unité : nulle au bord (pas de contour visible), faible au ras du sol, plus faible en haut.
fn densite(p: vec3<f32>) -> f32 {
    let bord = saturate(1.0 - dot(p, p));
    let y = p.y;
    return bord * bord * smoothstep(0.0, 0.2, y) * (1.0 - 0.6 * saturate(y));
}

@fragment
fn fragment(i: VersFragment) -> @location(0) vec4<f32> {
    if (i.zone.x <= 0.0 || max(u.couleur.r, max(u.couleur.g, u.couleur.b)) <= 0.0) {
        discard;
    }
    let o = i.camera_locale;
    let d = i.local - o;
    // Entrée du rayon dans la sphère unité : |o + t d|² = 1, plus petite racine, bornée à [0, 1].
    let a = max(dot(d, d), 1e-8);
    let b = dot(o, d);
    let c = dot(o, o) - 1.0;
    let disc = max(b * b - a * c, 0.0);
    let t0 = clamp((-b - sqrt(disc)) / a, 0.0, 1.0);
    var somme = 0.0;
    for (var k = 0u; k < PAS; k = k + 1u) {
        let t = mix(t0, 1.0, (f32(k) + 0.5) / f32(PAS));
        somme = somme + densite(o + t * d);
    }
    // Longueur monde de la corde, rapportée au rayon : sans unité, ≈ 1 au travers d'une zone pleine.
    let corde = (1.0 - t0) * distance(view.world_position, i.monde);
    let epaisseur = somme / f32(PAS) * corde / max(i.zone.y, 1.0);
    let lueur = u.couleur.rgb * (i.zone.x * epaisseur);
    if (max(lueur.r, max(lueur.g, lueur.b)) <= 1e-5) {
        discard;
    }
    // Opacité nulle (prémultiplié) : la couleur s'ajoute à la scène.
    return vec4<f32>(lueur, 0.0);
}

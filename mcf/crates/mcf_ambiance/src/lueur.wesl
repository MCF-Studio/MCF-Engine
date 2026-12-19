// Lueur de la ville (mcf_ambiance::lueur) : un ellipsoïde aplati par zone, posé au sol, faces avant seulement,
// additif, sans écriture de profondeur. Le fragment est sur la face avant : le rayon de vue entre dans l'ellipsoïde
// au fragment (t = 1) et sort en t1, ou plus tôt s'il descend sous la base de la lueur (au-dessus des toits). Le shader intègre la densité sur
// cette corde. Faces avant, et pas arrière : une face arrière est cachée par le sol opaque mais pas par l'eau, ce
// qui dessinait un bord dur sur la côte (essai du 2026-12-19). La caméra n'est jamais dedans (effacement).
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
    // force × effacement près de la caméra, rayon (m), hauteur (m)
    @location(3) @interpolate(flat) zone: vec3<f32>,
};

const PAS: u32 = 8u;
// Base de la lueur au-dessus du sol (m) : densité nulle sous les toits, pleine au-dessus. Le voile ne touche
// jamais le sol ni l'eau : aucun bord sur la côte, aucune tache vue d'en haut (retour de Boss, 2026-12-19).
const BASE_M: vec2<f32> = vec2<f32>(60.0, 110.0);
// Composante verticale de la direction du regard : sous la première valeur (regard vers le bas), rien ; au-dessus
// de la seconde (horizon, ciel), plein.
const REGARD_Y: vec2<f32> = vec2<f32>(-0.22, -0.03);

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
    // Effacée près de la caméra : jamais de brouillard orange dans la rue. Nulle sous un rayon (rayon ≥ hauteur :
    // la caméra est alors hors de l'ellipsoïde, dont les faces avant restent visibles).
    let effacement = smoothstep(echelle.x, 1.6 * echelle.x, distance(camera, centre));
    let force = f32(get_tag(s.instance)) / 1000.0;
    o.zone = vec3<f32>(force * effacement, echelle.x, echelle.y);
    o.clip = view.clip_from_world * vec4<f32>(monde, 1.0);
    return o;
}

// Densité dans la sphère unité : nulle au bord (pas de contour visible), nulle sous `base` (y local des toits),
// plus faible en haut.
fn densite(p: vec3<f32>, base: vec2<f32>) -> f32 {
    let bord = saturate(1.0 - dot(p, p));
    let y = p.y;
    return bord * bord * smoothstep(base.x, base.y, y) * (1.0 - 0.6 * saturate(y));
}

@fragment
fn fragment(i: VersFragment) -> @location(0) vec4<f32> {
    // Regard vers le bas (vue de haut) : la lueur ne se pose pas sur le sol.
    let regard = smoothstep(REGARD_Y.x, REGARD_Y.y, normalize(i.monde - view.world_position).y);
    if (i.zone.x * regard <= 0.0 || max(u.couleur.r, max(u.couleur.g, u.couleur.b)) <= 0.0) {
        discard;
    }
    let base = BASE_M / max(i.zone.z, 1.0);
    let o = i.camera_locale;
    let d = i.local - o;
    // Sortie du rayon de la sphère unité : |o + t d|² = 1, plus grande racine (au moins 1 : entrée au fragment).
    let a = max(dot(d, d), 1e-8);
    let b = dot(o, d);
    let c = dot(o, o) - 1.0;
    let disc = max(b * b - a * c, 0.0);
    var t1 = max((-b + sqrt(disc)) / a, 1.0);
    // Le rayon s'arrête à la base (rien n'est compté sous les toits) : les 8 échantillons restent dans la lueur.
    if (d.y < 0.0) {
        t1 = min(t1, max((base.x - o.y) / d.y, 1.0));
    }
    var somme = 0.0;
    for (var k = 0u; k < PAS; k = k + 1u) {
        let t = mix(1.0, t1, (f32(k) + 0.5) / f32(PAS));
        somme = somme + densite(o + t * d, base);
    }
    // Longueur monde de la corde (|d| monde = distance caméra-fragment par unité de t), rapportée au rayon : sans
    // unité, ≈ 1 au travers d'une zone pleine.
    let corde = (t1 - 1.0) * distance(view.world_position, i.monde);
    let epaisseur = somme / f32(PAS) * corde / max(i.zone.y, 1.0);
    let lueur = u.couleur.rgb * (i.zone.x * regard * epaisseur);
    if (max(lueur.r, max(lueur.g, lueur.b)) <= 1e-5) {
        discard;
    }
    // Opacité nulle (prémultiplié) : la couleur s'ajoute à la scène.
    return vec4<f32>(lueur, 0.0);
}

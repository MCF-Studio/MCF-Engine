// Lueur de la ville (mcf_ambiance::lueur) : un ellipsoïde aplati par zone, posé au sol, deux faces, additif, sans
// écriture de profondeur. Le shader intègre la densité sur la corde du rayon de vue dans l'ellipsoïde, coupée à la
// base de la lueur (au-dessus des toits).
//  * Caméra dehors : faces avant seulement. Le rayon entre au fragment (t = 1) et sort en t1. Une face arrière seule
//    était cachée par le sol opaque mais pas par l'eau : bord dur sur la côte (essai du 2026-12-19).
//  * Caméra dedans (au sol dans la ville) : faces arrière seulement, bande simple près de l'horizon (pas de corde :
//    au sol, la corde au-dessus des toits est courte et au bord, essai du 2026-12-19 = ciel noir). Faible
//    (INTERIEUR), gris-orangé, nulle au-dessus de ≈ 21° et sous l'horizon (retour de Boss, étape 2b). Rien dans
//    la rue : la bande est sur le ciel seulement.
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
    // force, rayon (m), hauteur (m)
    @location(3) @interpolate(flat) zone: vec3<f32>,
    // passage dehors → dedans : 0 au bord de l'ellipsoïde (et dedans), 1 à 1,6 fois sa taille
    @location(4) @interpolate(flat) eloignement: f32,
};

const PAS: u32 = 8u;
// Base de la lueur au-dessus du sol (m) : densité nulle sous les toits, pleine au-dessus. Le voile ne touche
// jamais le sol ni l'eau : aucun bord sur la côte, aucune tache vue d'en haut (retour de Boss, 2026-12-19).
const BASE_M: vec2<f32> = vec2<f32>(60.0, 110.0);
// Composante verticale de la direction du regard : sous la première valeur (regard vers le bas), rien ; au-dessus
// de la seconde (horizon, ciel), plein.
const REGARD_Y: vec2<f32> = vec2<f32>(-0.22, -0.03);
// Caméra dans la ville : part gardée de la lueur, et hauteur du regard où elle s'efface (sin 6° → sin 21° :
// moitié vers 13°). Essai du 2026-12-19 : 0,35 jusqu'à 25° = ciel brun jusqu'en haut de l'image, trop fort.
const INTERIEUR: f32 = 0.2;
const HORIZON_Y: vec2<f32> = vec2<f32>(0.10, 0.36);
// Mélange vers le gris (luminance gardée) quand la caméra est dans la ville.
const GRIS: f32 = 0.6;
// Bas de la bande vue de la ville : rien sous l'horizon (eau, sol), pleine un peu au-dessus.
const SOUS_HORIZON_Y: vec2<f32> = vec2<f32>(-0.01, 0.04);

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
    o.eloignement = smoothstep(1.0, 1.6, length(o.camera_locale));
    o.zone = vec3<f32>(f32(get_tag(s.instance)) / 1000.0, echelle.x, echelle.y);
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
fn fragment(i: VersFragment, @builtin(front_facing) avant: bool) -> @location(0) vec4<f32> {
    let o = i.camera_locale;
    let dedans = dot(o, o) < 1.0;
    // Dehors : faces avant ; dedans : faces arrière (une seule corde par pixel).
    if (avant == dedans || max(u.couleur.r, max(u.couleur.g, u.couleur.b)) <= 0.0) {
        discard;
    }
    let dir = normalize(i.monde - view.world_position);
    // Regard vers le bas (vue de haut) : la lueur ne se pose pas sur le sol.
    let regard = smoothstep(REGARD_Y.x, REGARD_Y.y, dir.y);
    // Près de la ville et dedans : faible, seulement près de l'horizon ; plein loin de la ville.
    let proche = INTERIEUR * (1.0 - smoothstep(HORIZON_Y.x, HORIZON_Y.y, dir.y));
    let poids = i.zone.x * regard * mix(proche, 1.0, i.eloignement);
    if (poids <= 0.0) {
        discard;
    }
    let c = u.couleur.rgb;
    let gris = vec3<f32>(dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)));
    let teinte = mix(mix(c, gris, GRIS), c, i.eloignement);
    if (!avant) {
        // Dedans : bande près de l'horizon, sans corde.
        let bande = teinte * (poids * smoothstep(SOUS_HORIZON_Y.x, SOUS_HORIZON_Y.y, dir.y));
        if (max(bande.r, max(bande.g, bande.b)) <= 1e-5) {
            discard;
        }
        return vec4<f32>(bande, 0.0);
    }
    let base = BASE_M / max(i.zone.z, 1.0);
    let d = i.local - o;
    // Sortie du rayon de la sphère unité : |o + t d|² = 1, plus grande racine (au moins 1 : entrée au fragment).
    let a = max(dot(d, d), 1e-8);
    let b = dot(o, d);
    let cc = dot(o, o) - 1.0;
    let disc = max(b * b - a * cc, 0.0);
    var t0 = 1.0;
    var t1 = max((-b + sqrt(disc)) / a, 1.0);
    // Rien n'est compté sous la base (sous les toits) : les 8 échantillons restent dans la lueur.
    if (d.y < 0.0) {
        t1 = min(t1, max((base.x - o.y) / d.y, t0));
    } else if (d.y > 0.0 && o.y < base.x) {
        t0 = max(t0, min((base.x - o.y) / d.y, t1));
    }
    if (t1 <= t0) {
        discard;
    }
    var somme = 0.0;
    for (var k = 0u; k < PAS; k = k + 1u) {
        let t = mix(t0, t1, (f32(k) + 0.5) / f32(PAS));
        somme = somme + densite(o + t * d, base);
    }
    // Longueur monde de la corde (|d| monde = distance caméra-fragment par unité de t), rapportée au rayon : sans
    // unité, ≈ 1 au travers d'une zone pleine.
    let corde = (t1 - t0) * distance(view.world_position, i.monde);
    let epaisseur = somme / f32(PAS) * corde / max(i.zone.y, 1.0);
    let lueur = teinte * (poids * epaisseur);
    if (max(lueur.r, max(lueur.g, lueur.b)) <= 1e-5) {
        discard;
    }
    // Opacité nulle (prémultiplié) : la couleur s'ajoute à la scène.
    return vec4<f32>(lueur, 0.0);
}

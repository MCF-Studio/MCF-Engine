import mcf_meteo::routes_peintes::lire_routes;
import mcf_meteo::vitres_allumees::lumiere_vitre;
// Surfaces mouillées, flaques et neige, par-dessus le StandardMaterial de Bevy. Porté de `WetSurface.hlsli` de
// SkyForge (d'après Lagarde, « Water drop », 2013) :
//  1. L'eau remplit les pores : l'albédo s'assombrit, d'autant plus que le matériau est poreux.
//  2. Un film d'eau lisse la surface : la rugosité baisse.
//  3. Dans les flaques (surfaces planes, creux du bruit), l'eau domine : rugosité ~0, normale plate avec les
//     ondulations des impacts de pluie.
//  4. La neige recouvre les faces tournées vers le ciel.
//  5. Le givre (objets seulement : bâtiments, véhicules, décor), discret : fleurs de givre sur les vitres, liseré
//     sur les arêtes arrondies, quelques cristaux sur les faces planes, une légère pellicule ailleurs.
//  6. Vitre de bâtiment (`vitre.w = 1`, `mcf_ambiance::fenetres`) : la lumière de la fenêtre allumée, par-dessus
//     l'eau et le givre (`vitres_allumees.wesl`).
// Les zones abritées (carte des abris) restent sèches et sans neige.
// 0. Avant tout cela, la peinture du sol (bitume, gravier, dalles… peints sur le terrain) remplace l'herbe : l'eau et la
//    neige se posent ensuite sur le revêtement, avec sa porosité.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
    mesh_view_bindings::{globals, view},
    mesh_functions::get_world_from_local,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct ExtensionMeteo {
    mouillage: f32,
    flaques: f32,
    neige: f32,
    pluie: f32,          // intensité de la pluie (ondulations dans les flaques)
    porosite: f32,       // 0 = métal / verre, 1 = très poreux (terre, béton brut)
    reception_flaques: f32, // 0 = jamais de flaques (murs, toits en pente), 1 = sol
    niveau_mer: f32,     // niveau de la mer (m)
    hauteur_mouillee: f32, // hauteur au-dessus de la mer jusqu'où les vagues mouillent le sable (m)
    givre: f32,          // givre sur les objets, [0, 1]
    reception_givre: f32, // 1 = objet (reçoit le givre), 0 = sol, routes
    eau_locale: f32,     // 1 = la carte d'eau locale (eau embarquée sur un pont) est active
    _r1: f32,
    abris: vec4<f32>,    // carte des abris : inutilisé (0), inutilisé (0), côté d'une case, cases par côté
    rivage: vec4<f32>,   // grille du rivage : 0, 0, 0, 1 si active (origine et côté : dans carte_rivage)
    grille_eau: vec4<f32>, // carte d'eau locale (UV_1, m) : origine u, origine v, 1 / largeur, 1 / profondeur
    neige_altitude: vec4<f32>, // altitude de début (m), fondu (m), pente max (tangente), 1 si active
    vitre: vec4<f32>,    // vitre de bâtiment : part allumée, jour, luminance, 1 si vitre
};

@group(constants::MATERIAL_BIND_GROUP) @binding(113) var<uniform> distance_routes: f32;
@group(constants::MATERIAL_BIND_GROUP) @binding(114) var<uniform> marin: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> meteo: ExtensionMeteo;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var carte_abris: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var carte_rivage: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var carte_eau: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var echantillonneur_eau: sampler;

struct UniformesSol {
    peinture: vec4<f32>, // coin x, z du premier texel de `carte_peinture` (m), texels par mètre, 1 si active
    couches: array<vec4<f32>, 20>, // par couche : x = 1 / répétition (m⁻¹), y = porosité, z = relief, w = sans motif
    biomes: vec4<f32>, // coin x, z du premier texel de `carte_biomes` (m), texels par mètre, 1 si active
    sols_biome: array<vec4<f32>, 8>, // par code : couche A, couche B, part de B, 1 si défini
    neige: vec4<f32>, // couches de neige (trois rangs), 1 si les tableaux portent la neige (terrain)
};

@group(constants::MATERIAL_BIND_GROUP) @binding(105) var carte_peinture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var sol_couleur: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var sol_echantillonneur: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var sol_normale: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var sol_arm: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> sol: UniformesSol;
@group(constants::MATERIAL_BIND_GROUP) @binding(115) var carte_biomes: texture_2d<f32>;

fn hachage(x_in: u32) -> u32 {
    var x = x_in;
    x ^= x >> 16u; x *= 0x7feb352du;
    x ^= x >> 15u; x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}
fn hachage_f(x: u32) -> f32 { return f32(hachage(x) & 0x00FFFFFFu) / 16777216.0; }
fn hachage33(c: vec3<i32>) -> vec3<f32> {
    let h = hachage(u32(c.x) ^ hachage(u32(c.y) ^ hachage(u32(c.z))));
    return vec3<f32>(hachage_f(h), hachage_f(h ^ 0x9E3779B9u), hachage_f(h ^ 0x85EBCA6Bu));
}

// Bruit de valeur 2D lissé, pour placer les flaques.
fn bruit_valeur(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hachage33(vec3<i32>(i, 7)).x;
    let b = hachage33(vec3<i32>(i + vec2<i32>(1, 0), 7)).x;
    let c = hachage33(vec3<i32>(i + vec2<i32>(0, 1), 7)).x;
    let d = hachage33(vec3<i32>(i + vec2<i32>(1, 1), 7)).x;
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Coordonnées dans le plan de la face (projection sur l'axe dominant de la normale) : motifs sur toute orientation.
fn plan_local(p: vec3<f32>, n: vec3<f32>) -> vec2<f32> {
    let a = abs(n);
    if (a.y >= a.x && a.y >= a.z) {
        return p.xz;
    }
    if (a.x >= a.z) {
        return p.zy;
    }
    return p.xy;
}

fn sous_abri(p: vec3<f32>) -> bool {
    let n = i32(meteo.abris.w);
    if (n <= 0) {
        return false;
    }
    // Origine (x, z) de la grille : 2 premières cases de la ligne n de la texture, pas un uniforme. Le matériau ne
    // change donc pas quand la caméra bouge (C-2026-12-15-E3, voir `GrilleAbris::image`).
    let o = vec2<f32>(textureLoad(carte_abris, vec2<i32>(0, n), 0).r, textureLoad(carte_abris, vec2<i32>(1, n), 0).r);
    let c = vec2<i32>(floor((p.xz - o) / meteo.abris.z));
    if (any(c < vec2<i32>(0)) || any(c >= vec2<i32>(n))) {
        return false;
    }
    // Petite marge : une surface juste sous le toit est abritée, le toit lui-même ne l'est pas.
    return p.y < textureLoad(carte_abris, c, 0).r - 0.05;
}

// Sable mouillé par les vagues de bord : sous la hauteur atteinte par l'eau (jet de rive), et seulement près du
// rivage (distance signée de la grille du rivage, lue au plus proche : les cases font 2 m).
fn rive_mouillee(p: vec3<f32>) -> f32 {
    if (meteo.rivage.w <= 0.0) {
        return 0.0;
    }
    // La carte fait 2n × (n + 1) texels : la moitié gauche porte le fond et la distance ; la ligne n porte la
    // grille (origine x, origine z, côté, 1 si active), pas un uniforme : le matériau ne change pas quand la grille
    // suit la caméra (C-2026-12-15-E3).
    let n = vec2<i32>(i32(textureDimensions(carte_rivage).x) / 2);
    let g = textureLoad(carte_rivage, vec2<i32>(0, n.y), 0);
    if (g.w <= 0.0 || g.z <= 0.0) {
        return 0.0;
    }
    let c = vec2<i32>(floor((p.xz - g.xy) / g.z * vec2<f32>(n)));
    if (any(c < vec2<i32>(0)) || any(c >= n)) {
        return 0.0;
    }
    let distance = textureLoad(carte_rivage, c, 0).g;
    let pres = 1.0 - smoothstep(40.0, 60.0, distance);
    // Limite légèrement ondulée (motif de ~7 m, ±4 cm de hauteur : sur une plage en pente douce, une plus grande
    // variation donnait des taches sur des dizaines de mètres), fondu sur 25 cm (sable humide puis sec).
    let bord = (bruit_valeur(p.xz * 0.15) - 0.5) * 0.08;
    let h = p.y - meteo.niveau_mer;
    return pres * (1.0 - smoothstep(meteo.hauteur_mouillee - 0.25, meteo.hauteur_mouillee, h + bord));
}

// Ondulations des impacts de pluie : anneaux qui s'élargissent, une goutte par cellule et par période.
fn ondulations(xz: vec2<f32>, temps: f32, intensite: f32) -> vec3<f32> {
    var grad = vec2<f32>(0.0);
    for (var couche = 0; couche < 2; couche++) {
        let p = xz * (2.5 + f32(couche) * 1.3) + f32(couche) * 17.0;
        let cellule = vec2<i32>(floor(p));
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let c = cellule + vec2<i32>(x, y);
                let h = hachage33(vec3<i32>(c, couche));
                let centre = vec2<f32>(c) + h.xy;
                let t = fract(temps * 1.2 + h.z);
                let dv = p - centre;
                let r = length(dv);
                let anneau = r - t * 0.9;
                let onde = sin(anneau * 40.0) * exp(-anneau * anneau * 400.0) * (1.0 - t) * (1.0 - t);
                grad += dv / max(r, 1e-3) * onde;
            }
        }
    }
    grad *= intensite * 0.25;
    return normalize(vec3<f32>(-grad.x, 1.0, -grad.y));
}

// Rides de l'eau du pont : relief d'un bruit à deux échelles, allongé dans le sens du courant (`axe` unitaire).
fn ride(q: vec2<f32>, axe: vec2<f32>) -> f32 {
    let r = vec2<f32>(dot(q, axe) * 0.6, dot(q, vec2<f32>(-axe.y, axe.x)));
    return bruit_valeur(r * 3.0) * 0.6 + bruit_valeur(r * 8.0 + 13.0) * 0.4;
}

fn pente_ride(q: vec2<f32>, axe: vec2<f32>) -> vec2<f32> {
    let e = 0.02;
    return vec2<f32>(
        ride(q + vec2<f32>(e, 0.0), axe) - ride(q - vec2<f32>(e, 0.0), axe),
        ride(q + vec2<f32>(0.0, e), axe) - ride(q - vec2<f32>(0.0, e), axe),
    ) / (2.0 * e);
}

// Ruissellement sur les faces raides (murs, carrosseries, poteaux) : des filets d'eau verticaux, légèrement
// sinueux, parcourus par des gouttes qui descendent. Renvoie (intensité, écart au centre du filet).
fn ruissellement(p: vec3<f32>, tangente: vec3<f32>, temps: f32) -> vec2<f32> {
    let u = dot(p, tangente) * 22.0;   // filets tous les ~4,5 cm
    let colonne = i32(floor(u));
    let h = hachage33(vec3<i32>(colonne, 91, 13));
    if (h.x > 0.4) {
        return vec2<f32>(0.0);
    }
    let sinuosite = (bruit_valeur(vec2<f32>(f32(colonne) * 7.3, p.y * 2.5)) - 0.5) * 0.5;
    let ecart = fract(u) - 0.5 - sinuosite;
    let filet = 1.0 - smoothstep(0.1, 0.28, abs(ecart));
    // Goutte qui descend le filet : tête nette en bas, traînée qui s'efface au-dessus.
    let s = fract(-p.y * 0.7 - temps * (0.5 + 0.8 * h.y) + h.z);
    return vec2<f32>(filet * (0.2 + 0.8 * smoothstep(0.55, 1.0, s)), ecart);
}

// Revêtement peint sous `p` : couleur, normale (monde), ARM, porosité et part (0 à 1).
struct SolPeint {
    couleur: vec3<f32>,
    normale: vec3<f32>,
    arm: vec3<f32>,
    porosite: f32,
    part: f32,
};

// Une couche lue sous `p` : couleur, normale (monde), ARM.
struct EchantillonSol {
    couleur: vec3<f32>,
    normale: vec3<f32>,
    arm: vec3<f32>,
};

// Enrobé fin des chaussées uniquement. Coordonnées monde continues entre les bras,
// le centre du carrefour et les tuiles. Les granulats s'effacent avant de scintiller.
fn enrobe_fin(xz: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, ng: vec3<f32>) -> EchantillonSol {
    let pixel = max(length(dx), length(dy));
    let q = vec2<f32>(0.8 * xz.x - 0.6 * xz.y, 0.6 * xz.x + 0.8 * xz.y);
    let nuances = (bruit_valeur(q * 0.43) - 0.5) * (1.0 - smoothstep(0.6, 2.3, pixel));
    var grain = 0.0;
    var pente = vec2<f32>(0.0);
    if (pixel < 0.08) {
        let moyen = (bruit_valeur(xz * 12.5) - 0.5) * (1.0 - smoothstep(0.02, 0.08, pixel));
        grain = moyen * 0.18;
        if (pixel < 0.009) {
            let fin = 1.0 - smoothstep(0.002, 0.009, pixel);
            let uv = q * 112.0;
            let i = vec2<i32>(floor(uv));
            let f = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), fract(uv));
            let a = hachage33(vec3<i32>(i, 31));
            let b = hachage33(vec3<i32>(i + vec2<i32>(1, 0), 31));
            let c = hachage33(vec3<i32>(i + vec2<i32>(0, 1), 31));
            let d = hachage33(vec3<i32>(i + vec2<i32>(1, 1), 31));
            let grains = mix(mix(a, b, f.x), mix(c, d, f.x), f.y) - 0.5;
            grain += grains.x * (0.50 * fin);
            pente = grains.yz * (0.14 * fin);
        }
    }
    var e: EchantillonSol;
    e.couleur = vec3<f32>(0.075, 0.079, 0.084) * (1.0 + nuances * 0.17 + grain);
    e.normale = normalize(ng + vec3<f32>(pente.x, 0.0, pente.y));
    e.arm = vec3<f32>(0.98, 0.82 - grain * 0.18, 0.0);
    return e;
}

// Normale d'une carte (convention OpenGL, déjà ramenée à [-1, 1]) dans le repère de la surface `ng`, la texture étant
// projetée avec `u_axe` (sens où u croît) et `v_axe` (sens où v croît).
fn normale_projetee(nt: vec3<f32>, ng: vec3<f32>, u_axe: vec3<f32>, v_axe: vec3<f32>) -> vec3<f32> {
    let tg = normalize(u_axe - ng * dot(ng, u_axe));
    let bt = normalize(v_axe - ng * dot(ng, v_axe) - tg * dot(tg, v_axe));
    return normalize(tg * nt.x + bt * nt.y + ng * normalize(nt).z);
}

// Lit une couche avec une projection : `uv` en mètres × répétition, `gx`, `gy` ses dérivées écran.
fn lire_projection(
    couche: i32, uv: vec2<f32>, gx: vec2<f32>, gy: vec2<f32>, ng: vec3<f32>, u_axe: vec3<f32>, v_axe: vec3<f32>,
) -> EchantillonSol {
    var e: EchantillonSol;
    e.couleur = textureSampleGrad(sol_couleur, sol_echantillonneur, uv, couche, gx, gy).rgb;
    let nt = textureSampleGrad(sol_normale, sol_echantillonneur, uv, couche, gx, gy).rgb * 2.0 - 1.0;
    e.normale = normale_projetee(nt, ng, u_axe, v_axe);
    e.arm = textureSampleGrad(sol_arm, sol_echantillonneur, uv, couche, gx, gy).rgb;
    return e;
}

// Comme `lire_projection`, sans répétition visible. Les textures sans motif (sable, gravier, terre, bitume, béton :
// `w` des réglages à 1) sont relues tournées et décalées par plaques de quelques répétitions,
// fondues au bord des plaques (second tirage seulement dans ces fondus) ; les textures à motif (pavés, dalles)
// gardent l'alignement de leurs joints. Toutes reçoivent une légère variation de teinte à grande échelle.
fn lire_couche(
    couche: i32, uv: vec2<f32>, gx: vec2<f32>, gy: vec2<f32>, ng: vec3<f32>, u_axe: vec3<f32>, v_axe: vec3<f32>,
) -> EchantillonSol {
    let melange = sol.couches[couche].w > 0.5;
    let b = select(0.0, smoothstep(0.4, 0.6, bruit_valeur(uv * 0.27 + 17.0)), melange);
    var e: EchantillonSol;
    e.couleur = vec3<f32>(0.0);
    e.normale = vec3<f32>(0.0);
    e.arm = vec3<f32>(0.0);
    if (b < 1.0) {
        let a = lire_projection(couche, uv, gx, gy, ng, u_axe, v_axe);
        e.couleur += a.couleur * (1.0 - b);
        e.normale += a.normale * (1.0 - b);
        e.arm += a.arm * (1.0 - b);
    }
    if (b > 0.0) {
        // Rotation de ~48° (un quart de tour garderait les traînées alignées sur la même grille) ; les axes du
        // repère tournent avec.
        let rot = mat2x2<f32>(0.6735, 0.7392, -0.7392, 0.6735); // colonnes : (cos, sin), (−sin, cos)
        let c = lire_projection(
            couche, rot * uv + vec2<f32>(0.37, 0.61), rot * gx, rot * gy, ng,
            0.6735 * u_axe - 0.7392 * v_axe, 0.7392 * u_axe + 0.6735 * v_axe,
        );
        e.couleur += c.couleur * b;
        e.normale += c.normale * b;
        e.arm += c.arm * b;
    }
    let teinte = bruit_valeur(uv * 0.11 + 5.0) * 0.6 + bruit_valeur(uv * 0.043 + 9.0) * 0.4;
    e.couleur *= mix(0.88, 1.1, teinte);
    e.normale = normalize(e.normale);
    return e;
}

// Hauteur apparente d'un revêtement (0 à 1) : les creux sont sombres et occultés (joints, interstices du gravier).
fn hauteur_sol(e: EchantillonSol) -> f32 {
    let lum = dot(e.couleur, vec3<f32>(0.2126, 0.7152, 0.0722));
    return saturate(e.arm.r * 0.6 + sqrt(lum) * 0.6 - 0.15);
}

// Une couche sous `p`, projetée du dessus (u = +X, v = +Z) et, sur les pentes raides, de côté (u horizontal, v vers
// le bas) : la texture ne s'étire plus sur les talus. Le côté ne coûte que là où la pente dépasse ~42°.
fn couche_sol(couche: i32, p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, ng: vec3<f32>) -> EchantillonSol {
    let k = sol.couches[couche].x;
    let cote = smoothstep(0.74, 0.64, abs(ng.y));
    var dessus: EchantillonSol;
    var flanc: EchantillonSol;
    if (cote < 1.0) {
        dessus = lire_couche(
            couche, p.xz * k, dx.xz * k, dy.xz * k, ng, vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0),
        );
    }
    if (cote > 0.0) {
        // Axe horizontal de la face : Z pour une face tournée vers ±X, X sinon (fixe : pas de glissement).
        let vers_x = abs(ng.x) > abs(ng.z);
        let u_axe = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), vers_x);
        let v_axe = vec3<f32>(0.0, -1.0, 0.0);
        let uv = vec2<f32>(dot(p, u_axe), -p.y) * k;
        let gx = vec2<f32>(dot(dx, u_axe), -dx.y) * k;
        let gy = vec2<f32>(dot(dy, u_axe), -dy.y) * k;
        flanc = lire_couche(couche, uv, gx, gy, ng, u_axe, v_axe);
    }
    if (cote <= 0.0) {
        return dessus;
    }
    if (cote >= 1.0) {
        return flanc;
    }
    // Dans la bande de passage, la projection la plus haute l'emporte (la jonction suit les joints au lieu d'un
    // fondu flou de deux motifs décalés).
    let w = saturate((cote - 0.5) * 2.5 + 0.5 + (hauteur_sol(flanc) - hauteur_sol(dessus)) * 2.0);
    var e: EchantillonSol;
    e.couleur = mix(dessus.couleur, flanc.couleur, w);
    e.normale = normalize(mix(dessus.normale, flanc.normale, w));
    e.arm = mix(dessus.arm, flanc.arm, w);
    return e;
}

// Les quatre texels voisins sont mélangés (interpolation bilinéaire pondérée par leur couverture, mêmes surfaces
// regroupées) ; un léger bruit déforme la position lue pour que les bords ne suivent pas la grille de 0,5 m. Puis
// mélange par hauteur : à la jonction de deux revêtements, le plus haut (pavé, pierre) passe devant le plus bas
// (joints, sable dans les interstices), et au bord de la peinture les reliefs débordent sur l'herbe. `dx`, `dy` :
// dérivées écran de p, prises hors de toute branche (échantillonnage avec gradients explicites).
fn sol_peint(p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, ng: vec3<f32>) -> SolPeint {
    var r: SolPeint;
    r.couleur = vec3<f32>(0.0);
    r.normale = vec3<f32>(0.0);
    r.arm = vec3<f32>(0.0);
    r.porosite = 0.0;
    r.part = 0.0;
    let bruit = bruit_valeur(p.xz * 1.9) * 0.65 + bruit_valeur(p.xz * 6.1 + 11.0) * 0.35;
    let bruit2 = bruit_valeur(p.zx * 1.9 + 31.0);
    let f = (p.xz - sol.peinture.xy) * sol.peinture.z - 0.5 + (vec2<f32>(bruit, bruit2) - 0.5) * 0.7;
    let i0 = vec2<i32>(floor(f));
    let t = fract(f);
    let dims = vec2<i32>(textureDimensions(carte_peinture));
    var codes = array<u32, 4>(0u, 0u, 0u, 0u);
    var poids = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    var n = 0u;
    for (var k = 0; k < 4; k++) {
        let o = vec2<i32>(k & 1, k >> 1u);
        let c = clamp(i0 + o, vec2<i32>(0), dims - vec2<i32>(1));
        let v = textureLoad(carte_peinture, c, 0).rg;
        let code = u32(round(v.r * 255.0));
        let wb = select(1.0 - t.x, t.x, o.x == 1) * select(1.0 - t.y, t.y, o.y == 1);
        let w = wb * v.g;
        if (code == 0u || code > 16u || w <= 0.0) {
            continue;
        }
        var trouve = false;
        for (var j = 0u; j < n; j++) {
            if (codes[j] == code) {
                poids[j] += w;
                trouve = true;
            }
        }
        if (!trouve) {
            codes[n] = code;
            poids[n] = w;
            n += 1u;
        }
    }
    let total = poids[0] + poids[1] + poids[2] + poids[3];
    if (total < 1e-3) {
        return r;
    }
    // Lecture des couches, puis poids par hauteur (relief de la couche en z de ses réglages).
    var lus: array<EchantillonSol, 4>;
    var h = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    var plus_haut = -1.0;
    var relief_moyen = 0.0;
    var hauteur_moyenne = 0.0;
    for (var j = 0u; j < n; j++) {
        let couche = i32(codes[j]) - 1;
        lus[j] = couche_sol(couche, p, dx, dy, ng);
        let relief = sol.couches[couche].z;
        let hj = hauteur_sol(lus[j]);
        let w = poids[j] / total;
        h[j] = w + (hj - 0.5) * relief * 2.0;
        plus_haut = max(plus_haut, h[j]);
        relief_moyen += relief * w;
        hauteur_moyenne += hj * w;
    }
    // Largeur de la transition : 0,2 en poids (franche, sans halo flou).
    var somme = 0.0;
    for (var j = 0u; j < n; j++) {
        h[j] = max(h[j] - (plus_haut - 0.2), 0.0);
        somme += h[j];
    }
    for (var j = 0u; j < n; j++) {
        let couche = i32(codes[j]) - 1;
        let w = h[j] / somme;
        r.couleur += lus[j].couleur * w;
        r.normale += lus[j].normale * w;
        r.arm += lus[j].arm * w;
        r.porosite += sol.couches[couche].y * w;
    }
    r.normale = normalize(r.normale);
    let bord = (total - 0.5) * 1.8 + (bruit - 0.5) * 0.5 + (hauteur_moyenne - 0.5) * relief_moyen * 1.6;
    r.part = saturate(bord + 0.5);
    return r;
}

// Sol d'un biome peint (onglet Nature) : couche A, et couche B par plaques de bruit basse fréquence.
fn lire_sol_biome(code: u32, p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, ng: vec3<f32>) -> EchantillonSol {
    let s = sol.sols_biome[code - 1u];
    let a = couche_sol(i32(s.x), p, dx, dy, ng);
    // Plaques de 15 à 40 m, bord fondu sur quelques mètres : aucun motif au pixel.
    let plaques = bruit_valeur(p.xz * 0.035 + f32(code) * 13.0) * 0.7 + bruit_valeur(p.xz * 0.11) * 0.3;
    let m = smoothstep(1.0 - s.z - 0.12, 1.0 - s.z + 0.12, plaques);
    if (m <= 0.0) {
        return a;
    }
    let b = couche_sol(i32(s.y), p, dx, dy, ng);
    var e: EchantillonSol;
    e.couleur = mix(a.couleur, b.couleur, m);
    e.normale = normalize(mix(a.normale, b.normale, m));
    e.arm = mix(a.arm, b.arm, m);
    return e;
}

// Sols des biomes sous `p` (image de 4 m par texel) : les quatre texels voisins, regroupés par code, position lue
// déformée par un bruit basse fréquence (bords sans escalier de 4 m). Part : densité peinte, bord doux.
fn sol_biome(p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, ng: vec3<f32>) -> SolPeint {
    var r: SolPeint;
    r.couleur = vec3<f32>(0.0);
    r.normale = vec3<f32>(0.0);
    r.arm = vec3<f32>(0.0);
    r.porosite = 0.0;
    r.part = 0.0;
    let bruit = bruit_valeur(p.xz * 0.21) * 0.7 + bruit_valeur(p.xz * 0.9 + 3.0) * 0.3;
    let bruit2 = bruit_valeur(p.zx * 0.21 + 41.0);
    let f = (p.xz - sol.biomes.xy) * sol.biomes.z - 0.5 + (vec2<f32>(bruit, bruit2) - 0.5) * 1.2;
    let i0 = vec2<i32>(floor(f));
    let t = fract(f);
    let dims = vec2<i32>(textureDimensions(carte_biomes));
    var codes = array<u32, 4>(0u, 0u, 0u, 0u);
    var poids = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    var n = 0u;
    for (var k = 0; k < 4; k++) {
        let o = vec2<i32>(k & 1, k >> 1u);
        let c = clamp(i0 + o, vec2<i32>(0), dims - vec2<i32>(1));
        let v = textureLoad(carte_biomes, c, 0).rg;
        let code = u32(round(v.r * 255.0));
        let wb = select(1.0 - t.x, t.x, o.x == 1) * select(1.0 - t.y, t.y, o.y == 1);
        let w = wb * v.g;
        if (code == 0u || code > 8u || w <= 0.0 || sol.sols_biome[min(code, 8u) - 1u].w < 0.5) {
            continue;
        }
        var trouve = false;
        for (var j = 0u; j < n; j++) {
            if (codes[j] == code) {
                poids[j] += w;
                trouve = true;
            }
        }
        if (!trouve) {
            codes[n] = code;
            poids[n] = w;
            n += 1u;
        }
    }
    let total = poids[0] + poids[1] + poids[2] + poids[3];
    if (total < 1e-3) {
        return r;
    }
    for (var j = 0u; j < n; j++) {
        let w = poids[j] / total;
        // Un biome à moins de 5 % du mélange n'est pas lu (coût : deux couches de plus par biome).
        if (w < 0.05) {
            continue;
        }
        let e = lire_sol_biome(codes[j], p, dx, dy, ng);
        let s = sol.sols_biome[codes[j] - 1u];
        r.couleur += e.couleur * w;
        r.normale += e.normale * w;
        r.arm += e.arm * w;
        r.porosite += mix(sol.couches[i32(s.x)].y, sol.couches[i32(s.y)].y, 0.5) * w;
    }
    r.normale = normalize(r.normale);
    // Densité 0,15 → bord du biome, 0,5 et plus → sol plein ; bruit large pour un bord irrégulier.
    r.part = smoothstep(0.1, 0.5, total + (bruit - 0.5) * 0.3);
    return r;
}

// Neige PBR du terrain (`sol.neige`) : couche A partout, B par plaques, C sur les pentes fortes (neige tassée par
// le vent). Projection du dessus et de côté (`couche_sol`) : pas d'étirement sur les talus.
fn neige_pbr(p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, ng: vec3<f32>, raide: f32) -> EchantillonSol {
    let a = couche_sol(i32(sol.neige.x), p, dx, dy, ng);
    let plaques = bruit_valeur(p.xz * 0.045 + 7.0) * 0.7 + bruit_valeur(p.xz * 0.13) * 0.3;
    let vers_b = smoothstep(0.5, 0.7, plaques);
    let m = max(vers_b, raide);
    if (m <= 0.0) {
        return a;
    }
    let b = couche_sol(i32(select(sol.neige.y, sol.neige.z, raide > vers_b)), p, dx, dy, ng);
    var e: EchantillonSol;
    e.couleur = mix(a.couleur, b.couleur, m);
    e.normale = normalize(mix(a.normale, b.normale, m));
    e.arm = mix(a.arm, b.arm, m);
    return e;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    let p = pbr_input.world_position.xyz;
    var porosite = meteo.porosite;
    // 0. Peinture du sol (dérivées prises ici, hors de toute branche).
    let dx_sol = dpdx(p);
    let dy_sol = dpdy(p);
    // 0 bis. Sol des biomes peints (onglet Nature), sous les routes et la peinture manuelle.
    if (sol.biomes.w > 0.5) {
        let b = sol_biome(p, dx_sol, dy_sol, normalize(pbr_input.world_normal));
        if (b.part > 0.0) {
            let a = b.part;
            pbr_input.material.base_color = vec4<f32>(
                mix(pbr_input.material.base_color.rgb, b.couleur, a),
                pbr_input.material.base_color.a,
            );
            pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, b.arm.g, a);
            pbr_input.material.metallic = mix(pbr_input.material.metallic, b.arm.b, a);
            pbr_input.diffuse_occlusion = mix(pbr_input.diffuse_occlusion, vec3<f32>(b.arm.r), a);
            pbr_input.N = normalize(mix(pbr_input.N, b.normale, a));
            porosite = mix(porosite, b.porosite, a);
        }
    }
    let route = lire_routes(p.xz, dx_sol.xz, dy_sol.xz, distance(p,view.world_position), distance_routes);
    if (route.part > 0.0 && route.surface > 0u && route.surface <= 8u) {
        let couche = i32(route.surface) - 1;
        let ng_route = normalize(pbr_input.world_normal);
        var revetement: EchantillonSol;
        if (route.surface == 1u) { // Surface::Bitume
            revetement = enrobe_fin(p.xz, dx_sol.xz, dy_sol.xz, ng_route);
        } else {
            revetement = couche_sol(couche, p, dx_sol, dy_sol, ng_route);
        }
        let a = route.part;
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb,revetement.couleur,a),pbr_input.material.base_color.a);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness,revetement.arm.g,a);
        pbr_input.material.metallic = mix(pbr_input.material.metallic,revetement.arm.b,a);
        pbr_input.diffuse_occlusion = mix(pbr_input.diffuse_occlusion,vec3<f32>(revetement.arm.r),a);
        pbr_input.N = normalize(mix(pbr_input.N,revetement.normale,a));
        porosite = mix(porosite,sol.couches[couche].y,a);
    }
    if (route.blanc > 0.0) {
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb,vec3<f32>(0.82),route.blanc),pbr_input.material.base_color.a);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness,0.65,route.blanc);
    }
    var part_peinture = 0.0;
    // La peinture manuelle vient après le dessin routier : les retouches restent possibles.
    if (sol.peinture.w > 0.5) {
        let peint = sol_peint(p, dx_sol, dy_sol, normalize(pbr_input.world_normal));
        part_peinture = peint.part;
        if (peint.part > 0.0) {
            let a = peint.part;
            pbr_input.material.base_color = vec4<f32>(
                mix(pbr_input.material.base_color.rgb, peint.couleur, a),
                pbr_input.material.base_color.a,
            );
            pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, peint.arm.g, a);
            pbr_input.material.metallic = mix(pbr_input.material.metallic, peint.arm.b, a);
            pbr_input.diffuse_occlusion = mix(pbr_input.diffuse_occlusion, vec3<f32>(peint.arm.r), a);
            pbr_input.N = normalize(mix(pbr_input.N, peint.normale, a));
            porosite = mix(porosite, peint.porosite, a);
        }
    }
    let n = pbr_input.N;
    // Matériau d'origine (avant l'eau) : repère le verre et les surfaces lisses pour le givre.
    let rugosite0 = pbr_input.material.perceptual_roughness;
    let metal0 = pbr_input.material.metallic;
    // Arêtes arrondies : la normale y tourne vite d'un pixel à l'autre. Dérivée calculée ici, hors de toute
    // branche (WGSL exige un flot de contrôle uniforme).
    let arete = saturate(length(fwidth(pbr_input.world_normal)) * 4.0);
    let expose = select(1.0, 0.0, sous_abri(p) || (marin.y > 0.5 && p.y < marin.x));
    let vers_ciel = saturate(n.y);

    // 0. Eau locale (eau embarquée sur un pont, voir `mcf_navire::eau_pont`) : pas de couche d'eau par-dessus, le
    // bois lui-même se mouille, se couvre d'un film qui court vers les dalots, puis sèche par plaques.
    // `uv_navire` : position dans le repère du navire (m) ; `axe_u`, `axe_v` : ses axes dans le monde (dérivées écran).
    var mouille_local = 0.0;
    var film_eau = 0.0;
    var h_eau = 0.0;
    var courant = vec2<f32>(0.0);
    var uv_navire = vec2<f32>(0.0);
    var axe_u = vec3<f32>(1.0, 0.0, 0.0);
    var axe_v = vec3<f32>(0.0, 0.0, 1.0);
@if(VERTEX_UVS_B) {
    if (meteo.eau_locale > 0.5) {
        uv_navire = in.uv_b;
        let dp1 = dpdx(p);
        let dp2 = dpdy(p);
        let du1 = dpdx(uv_navire);
        let du2 = dpdy(uv_navire);
        let det = du1.x * du2.y - du1.y * du2.x;
        if (abs(det) > 1e-12) {
            axe_u = normalize((dp1 * du2.y - dp2 * du1.y) / det);
            axe_v = normalize((dp2 * du1.x - dp1 * du2.x) / det);
        }
        let d = textureSampleLevel(carte_eau, echantillonneur_eau, (uv_navire - meteo.grille_eau.xy) * meteo.grille_eau.zw, 0.0);
        h_eau = d.r * d.r * 0.6;
        courant = (d.ba - 0.5) * 4.0;
        // Séchage par plaques : le bois sèche d'abord sur les bosses du bruit, les creux restent sombres.
        let grain = bruit_valeur(uv_navire * 1.7) * 0.6 + bruit_valeur(uv_navire * 6.0) * 0.4;
        let humide = smoothstep(0.0, 0.15, d.g) * smoothstep(grain - 0.12, grain + 0.06, d.g * 1.15);
        // Seulement le dessus du pont (la verticale du navire est v × u), pas les chants des planches.
        let dessus = smoothstep(0.3, 0.7, dot(normalize(pbr_input.world_normal), normalize(cross(axe_v, axe_u))));
        film_eau = smoothstep(0.0015, 0.008, h_eau) * dessus;
        mouille_local = max(humide * dessus, film_eau);
    }
}

    // 1-2. Surface mouillée (les faces verticales reçoivent moins de pluie).
    // Les vagues mouillent aussi sous un abri (un ponton), et toutes les faces.
    let mouillage = max(max(meteo.mouillage * expose * mix(0.6, 1.0, vers_ciel), rive_mouillee(p)), mouille_local);
    pbr_input.material.base_color = vec4<f32>(
        pbr_input.material.base_color.rgb * mix(1.0, mix(0.85, 0.45, porosite), mouillage),
        pbr_input.material.base_color.a,
    );
    pbr_input.material.perceptual_roughness = mix(
        pbr_input.material.perceptual_roughness,
        0.07,
        mouillage * mix(1.0, 0.55, porosite),
    );

    // 3. Flaques : seulement sur les surfaces quasi horizontales, dans les creux d'un bruit basse fréquence.
    let plat = smoothstep(0.92, 0.98, n.y) * meteo.reception_flaques;
    let creux = bruit_valeur(p.xz * 0.35) * 0.7 + bruit_valeur(p.xz * 1.3) * 0.3;
    let seuil = 1.0 - meteo.flaques * 0.75;
    let flaque = smoothstep(seuil, seuil + 0.06, creux) * plat * expose * step(0.001, meteo.flaques);
    if (flaque > 0.0) {
        pbr_input.material.base_color = vec4<f32>(
            pbr_input.material.base_color.rgb * mix(1.0, 0.55, flaque),
            pbr_input.material.base_color.a,
        );
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.02, flaque);
        // L'eau d'une flaque est plane, quel que soit le relief dessous.
        pbr_input.N = normalize(mix(pbr_input.N, vec3<f32>(0.0, 1.0, 0.0), flaque));
    }
    // Ronds d'impact : pleinement dans les flaques, plus discrets sur le film d'eau de tout sol mouillé exposé
    // à la pluie. Seulement près de la caméra (plus loin, ils sont plus petits qu'un pixel).
    let distance = length(view.world_position - p);
    let pres = 1.0 - smoothstep(18.0, 35.0, distance);
    let film = mouillage * smoothstep(0.85, 0.97, n.y) * expose * 0.4;
    let ronds = max(flaque, film) * step(0.01, meteo.pluie) * pres;
    if (ronds > 0.01) {
        let n_ronds = ondulations(p.xz, globals.time, meteo.pluie);
        pbr_input.N = normalize(mix(pbr_input.N, n_ronds, ronds));
    }

    // 3b. Eau du pont, toutes hauteurs (aucune couche par-dessus) : le bois vu à travers l'eau perd d'abord son rouge
    // (absorption, par mètre), puis l'eau de mer brassée, trouble, prend le dessus ; surface lisse ridée par le
    // courant (rides advectées, deux phases fondues pour ne jamais étirer le motif), plus agitée en eau profonde ;
    // écume en traînées là où l'eau court vite.
    if (film_eau > 0.01) {
        let absorbe = exp(-h_eau * vec3<f32>(9.0, 3.5, 2.8));
        let trouble = 1.0 - exp(-h_eau / 0.12);
        let vu = mix(pbr_input.material.base_color.rgb * absorbe, vec3<f32>(0.03, 0.07, 0.075), trouble * 0.85);
        pbr_input.material.base_color = vec4<f32>(
            mix(pbr_input.material.base_color.rgb, vu, film_eau),
            pbr_input.material.base_color.a,
        );
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.03, film_eau);
        let vitesse = length(courant);
        let axe = select(vec2<f32>(1.0, 0.0), courant / max(vitesse, 1e-4), vitesse > 0.05);
        let t = globals.time * 0.8;
        let ph0 = fract(t);
        let ph1 = fract(t + 0.5);
        let w0 = 1.0 - abs(2.0 * ph0 - 1.0);
        let depl = courant / 0.8;
        let q0 = uv_navire - depl * ph0;
        let q1 = uv_navire - depl * ph1 + vec2<f32>(0.37, 0.71);
        let pente = pente_ride(q0, axe) * w0 + pente_ride(q1, axe) * (1.0 - w0);
        let amplitude = (0.03 + 0.12 * saturate(vitesse / 1.5) + 0.06 * trouble) * film_eau;
        let n_geo = normalize(pbr_input.world_normal);
        let n_eau = normalize(n_geo - (axe_u * pente.x + axe_v * pente.y) * amplitude);
        pbr_input.N = normalize(mix(pbr_input.N, n_eau, film_eau));
        // Écume : traînées le long du courant, seulement dans l'eau qui court (> 0,8 m/s) et assez profonde.
        let motif = ride(q0 * 1.6, axe) * w0 + ride(q1 * 1.6, axe) * (1.0 - w0);
        let ecume = smoothstep(0.58, 0.8, motif) * smoothstep(0.8, 2.2, vitesse) * smoothstep(0.004, 0.025, h_eau);
        pbr_input.material.base_color = vec4<f32>(
            mix(pbr_input.material.base_color.rgb, vec3<f32>(0.82, 0.86, 0.87), ecume * 0.75),
            pbr_input.material.base_color.a,
        );
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.45, ecume);
    }

    // Ruissellement sur les faces raides exposées, tant qu'il pleut ou que la surface est encore mouillée.
    // Moins visible sur un matériau poreux, qui boit l'eau.
    let raide = (1.0 - smoothstep(0.55, 0.8, abs(n.y))) * expose * pres;
    let force = raide * max(meteo.pluie, meteo.mouillage * 0.3) * (1.0 - 0.6 * porosite);
    if (force > 0.01) {
        let tangente = normalize(cross(n, vec3<f32>(0.0, 1.0, 0.0)));
        let r = ruissellement(p, tangente, globals.time);
        let eau = r.x * force;
        pbr_input.material.base_color = vec4<f32>(
            pbr_input.material.base_color.rgb * mix(1.0, 0.72, eau),
            pbr_input.material.base_color.a,
        );
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.04, eau);
        // Filet bombé : la normale penche de part et d'autre de son centre.
        pbr_input.N = normalize(pbr_input.N + tangente * r.y * 2.0 * eau);
    }

    // 4. Neige : comme les flaques, elle vient par plaques qui grandissent avec la couche (bruit à trois
    // échelles), d'abord en pellicule claire, puis couvre tout. Seulement les faces tournées vers le ciel.
    // Neige d'altitude de la carte (`NeigeAltitude` de `mcf_vegetation`, même formule que `couverture`) : le plus
    // fort des deux. Le bruit de plaques donne un bord naturel dans le fondu.
    let couche_meteo = meteo.neige * expose * smoothstep(0.35, 0.8, vers_ciel);
    var couche_altitude = 0.0;
    if (meteo.neige_altitude.w > 0.5) {
        // Pente du relief (normale géométrique), pas `n` : la carte de normales du sol faisait passer le seuil de
        // pente d'un texel à l'autre (bord de neige en hachures, essai N2 du 15/12).
        let ny = max(normalize(pbr_input.world_normal).y, 0.001);
        let pente = sqrt(max(1.0 - ny * ny, 0.0)) / ny; // tangente de la pente
        let a = meteo.neige_altitude;
        couche_altitude = smoothstep(a.x, a.x + a.y, p.y) * (1.0 - smoothstep(a.z * 0.75, a.z, pente)) * expose;
    }
    let couche = max(couche_meteo, couche_altitude);
    // Neige météo : plaques fines (elle tombe partout). Neige d'altitude : plaques larges, seuil lissé, aucun motif
    // au pixel (les échelles de moins de 5 m faisaient des points au bord du fondu).
    let relief_fin = bruit_valeur(p.xz * 0.45) * 0.55 + bruit_valeur(p.xz * 1.7) * 0.3 + bruit_valeur(p.xz * 6.3) * 0.15;
    let relief_large = bruit_valeur(p.xz * 0.018) * 0.6 + bruit_valeur(p.xz * 0.06 + 5.0) * 0.3
        + bruit_valeur(p.xz * 0.2 + 9.0) * 0.1;
    let altitude_domine = couche_altitude >= couche_meteo;
    let relief_neige = select(relief_fin, relief_large, altitude_domine);
    let douceur = select(0.08, 0.22, altitude_domine);
    let seuil_neige = 1.0 - couche * 1.2;
    let plaque = smoothstep(seuil_neige - douceur, seuil_neige + douceur, relief_neige);
    let neige = plaque * mix(0.5, 1.0, saturate(couche * 1.6)) * step(0.001, couche);
    // Bord de la neige : sol mouillé par la fonte (plus sombre, plus lisse), sur le terrain seulement.
    let bord_fonte = smoothstep(0.0, 0.25, couche) * (1.0 - smoothstep(0.35, 0.9, neige)) * meteo.reception_flaques;
    if (bord_fonte > 0.0) {
        pbr_input.material.base_color = vec4<f32>(
            pbr_input.material.base_color.rgb * mix(1.0, 0.62, bord_fonte),
            pbr_input.material.base_color.a,
        );
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.35, bord_fonte);
    }
    if (neige > 0.0) {
        if (sol.neige.w > 0.5) {
            // Terrain : vraie neige (couleur, relief, ORM), moins sur les pentes raides où la roche reste visible.
            let ng = normalize(pbr_input.world_normal);
            let raide = 1.0 - smoothstep(0.6, 0.8, abs(ng.y));
            let e = neige_pbr(p, dx_sol, dy_sol, ng, raide);
            let a = neige * (1.0 - raide * 0.6);
            pbr_input.material.base_color = vec4<f32>(
                mix(pbr_input.material.base_color.rgb, e.couleur, a),
                pbr_input.material.base_color.a,
            );
            pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, e.arm.g, a);
            pbr_input.material.metallic = mix(pbr_input.material.metallic, 0.0, a);
            pbr_input.diffuse_occlusion = mix(pbr_input.diffuse_occlusion, vec3<f32>(e.arm.r), a);
            pbr_input.N = normalize(mix(pbr_input.N, e.normale, a));
        } else {
            pbr_input.material.base_color = vec4<f32>(
                mix(pbr_input.material.base_color.rgb, vec3<f32>(0.9, 0.92, 0.95), neige),
                pbr_input.material.base_color.a,
            );
            pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.75, neige);
            pbr_input.material.metallic = mix(pbr_input.material.metallic, 0.0, neige);
            pbr_input.N = normalize(mix(pbr_input.N, vec3<f32>(0.0, 1.0, 0.0), neige * 0.5));
        }
    }

    // 5. Givre : seulement sur les objets, lent à venir (voir `SurfacesMeteo::givre`), toujours discret.
    let givre = meteo.givre * meteo.reception_givre * mix(0.6, 1.0, expose) * select(1.0,0.0,marin.y > 0.5 && p.y < marin.x);
    if (givre > 0.001) {
        let q = plan_local(p, n);
        // Verre et surfaces très lisses non métalliques.
        let vitre = (1.0 - smoothstep(0.12, 0.3, rugosite0)) * (1.0 - metal0);
        // Fleurs de givre : bruit fractal fin qui gagne du terrain avec le givre.
        let motif = bruit_valeur(q * 3.0) * 0.5 + bruit_valeur(q * 9.0) * 0.3 + bruit_valeur(q * 27.0) * 0.2;
        let seuil_vitre = 1.0 - givre * 0.85;
        let fleurs = smoothstep(seuil_vitre, seuil_vitre + 0.12, motif) * vitre;
        // Liseré blanc sur les arêtes, une fois le givre bien pris.
        let lisere = arete * smoothstep(0.2, 0.8, givre) * 0.55;
        // Cristaux épars sur les faces planes tournées vers le ciel (hors vitres).
        let grain = hachage33(vec3<i32>(vec2<i32>(floor(q * 60.0)), 3)).x;
        let cristaux = step(1.0 - 0.12 * givre, grain) * smoothstep(0.6, 0.9, vers_ciel) * (1.0 - vitre) * 0.6;
        // Pellicule très légère partout.
        let pellicule = givre * givre * 0.1;
        let total = saturate(max(max(fleurs * 0.75, lisere), max(cristaux, pellicule)));
        pbr_input.material.base_color = vec4<f32>(
            mix(pbr_input.material.base_color.rgb, vec3<f32>(0.86, 0.9, 0.96), total),
            // Une vitre gelée laisse moins passer le jour.
            mix(pbr_input.material.base_color.a, 1.0, fleurs * 0.6),
        );
        pbr_input.material.perceptual_roughness = mix(
            pbr_input.material.perceptual_roughness,
            0.55,
            max(fleurs, lisere),
        );
    }

    // Fond marin : sable / roche selon la pente, perte des rouges avec la profondeur et caustiques mouvantes.
    if (marin.y > 0.5 && marin.w > 0.5 && p.y < marin.x) {
        let profondeur = max(marin.x - p.y, 0.0);
        let transmission = exp(-profondeur * vec3<f32>(0.065, 0.022, 0.014));
        let terrain = meteo.reception_flaques > 0.5 && meteo.reception_givre < 0.5;
        if (terrain && part_peinture < 0.01 && route.part < 0.01) {
            let grain = bruit_valeur(p.xz * 7.0) * 0.12 + bruit_valeur(p.xz * 0.25) * 0.1;
            let sable = vec3<f32>(0.44, 0.38, 0.25) + grain;
            let roche = vec3<f32>(0.19, 0.22, 0.20) + grain * 0.5;
            let pente = smoothstep(0.55,0.9,abs(pbr_input.world_normal.y));
            pbr_input.material.base_color = vec4<f32>(mix(roche,sable,pente),1.0);
            pbr_input.material.perceptual_roughness = 0.88;
        }
        let q = p.xz * 1.4;
        let t = globals.time * 0.6;
        let caustique = pow(1.0 - abs(sin(q.x + sin(q.y*0.73+t))*cos(q.y+sin(q.x*0.65-t))), 18.0)
            * exp(-profondeur*0.09) * max(pbr_input.world_normal.y,0.0) * marin.z;
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * transmission * (0.8 + caustique*1.5),pbr_input.material.base_color.a);
        pbr_input.material.emissive += vec4<f32>(vec3<f32>(0.12,0.20,0.17) * caustique,0.0);
    }
    // 6. Vitre allumée la nuit : après l'eau et le givre, la fenêtre reste lisible.
    if (meteo.vitre.w > 0.5 && meteo.vitre.x > 0.0) {
        var ilot_uv = vec2<f32>(0.0);
@if(VERTEX_UVS_B) {
        ilot_uv = in.uv_b;
}
        let origine = get_world_from_local(in.instance_index)[3].xyz;
        let lumiere = lumiere_vitre(meteo.vitre, p, pbr_input.world_normal, origine, ilot_uv);
        if (lumiere.w > 0.0) {
            pbr_input.material.emissive = vec4<f32>(
                pbr_input.material.emissive.rgb + lumiere.rgb,
                pbr_input.material.emissive.a,
            );
            // Une fenêtre allumée se voit comme un panneau plein, même si la vitre est transparente.
            pbr_input.material.base_color.a = max(pbr_input.material.base_color.a, 0.9);
        }
    }
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}

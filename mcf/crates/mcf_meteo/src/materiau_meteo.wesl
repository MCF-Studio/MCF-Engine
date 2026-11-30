// Surfaces mouillées, flaques et neige, par-dessus le StandardMaterial de Bevy. Porté de `WetSurface.hlsli` de
// SkyForge (d'après Lagarde, « Water drop », 2013) :
//  1. L'eau remplit les pores : l'albédo s'assombrit, d'autant plus que le matériau est poreux.
//  2. Un film d'eau lisse la surface : la rugosité baisse.
//  3. Dans les flaques (surfaces planes, creux du bruit), l'eau domine : rugosité ~0, normale plate avec les
//     ondulations des impacts de pluie.
//  4. La neige recouvre les faces tournées vers le ciel.
//  5. Le givre (objets seulement : bâtiments, véhicules, décor), discret : fleurs de givre sur les vitres, liseré
//     sur les arêtes arrondies, quelques cristaux sur les faces planes, une légère pellicule ailleurs.
// Les zones abritées (carte des abris) restent sèches et sans neige.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
    mesh_view_bindings::globals,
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
    givre: f32,          // givre sur les objets, [0, 1]
    reception_givre: f32, // 1 = objet (reçoit le givre), 0 = sol, routes
    abris: vec4<f32>,    // carte des abris : origine x, origine z, côté d'une case, cases par côté
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> meteo: ExtensionMeteo;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var carte_abris: texture_2d<f32>;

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
    let c = vec2<i32>(floor((p.xz - meteo.abris.xy) / meteo.abris.z));
    if (n <= 0 || any(c < vec2<i32>(0)) || any(c >= vec2<i32>(n))) {
        return false;
    }
    // Petite marge : une surface juste sous le toit est abritée, le toit lui-même ne l'est pas.
    return p.y < textureLoad(carte_abris, c, 0).r - 0.05;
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

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    let p = pbr_input.world_position.xyz;
    let n = pbr_input.N;
    // Matériau d'origine (avant l'eau) : repère le verre et les surfaces lisses pour le givre.
    let rugosite0 = pbr_input.material.perceptual_roughness;
    let metal0 = pbr_input.material.metallic;
    // Arêtes arrondies : la normale y tourne vite d'un pixel à l'autre. Dérivée calculée ici, hors de toute
    // branche (WGSL exige un flot de contrôle uniforme).
    let arete = saturate(length(fwidth(pbr_input.world_normal)) * 4.0);
    let expose = select(1.0, 0.0, sous_abri(p));
    let vers_ciel = saturate(n.y);

    // 1-2. Surface mouillée (les faces verticales reçoivent moins de pluie).
    let mouillage = meteo.mouillage * expose * mix(0.6, 1.0, vers_ciel);
    let porosite = meteo.porosite;
    pbr_input.material.base_color = vec4<f32>(
        pbr_input.material.base_color.rgb * mix(1.0, mix(0.85, 0.3, porosite), mouillage),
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
        let n_flaque = ondulations(p.xz, globals.time, meteo.pluie);
        pbr_input.N = normalize(mix(pbr_input.N, n_flaque, flaque));
    }

    // 4. Neige : comme les flaques, elle vient par plaques qui grandissent avec la couche (bruit à trois
    // échelles), d'abord en pellicule claire, puis couvre tout. Seulement les faces tournées vers le ciel.
    let couche = meteo.neige * expose * smoothstep(0.35, 0.8, vers_ciel);
    let relief_neige = bruit_valeur(p.xz * 0.45) * 0.55 + bruit_valeur(p.xz * 1.7) * 0.3 + bruit_valeur(p.xz * 6.3) * 0.15;
    let seuil_neige = 1.0 - couche * 1.2;
    let plaque = smoothstep(seuil_neige - 0.08, seuil_neige + 0.08, relief_neige);
    let neige = plaque * mix(0.5, 1.0, saturate(couche * 1.6)) * step(0.001, couche);
    if (neige > 0.0) {
        pbr_input.material.base_color = vec4<f32>(
            mix(pbr_input.material.base_color.rgb, vec3<f32>(0.9, 0.92, 0.95), neige),
            pbr_input.material.base_color.a,
        );
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.75, neige);
        pbr_input.material.metallic = mix(pbr_input.material.metallic, 0.0, neige);
        pbr_input.N = normalize(mix(pbr_input.N, vec3<f32>(0.0, 1.0, 0.0), neige * 0.5));
    }

    // 5. Givre : seulement sur les objets, lent à venir (voir `SurfacesMeteo::givre`), toujours discret.
    let givre = meteo.givre * meteo.reception_givre * mix(0.6, 1.0, expose);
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

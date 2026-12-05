// E-15 S1 : saleté et usure d'un véhicule, par-dessus le StandardMaterial de son modèle (`mcf/docs/etats-surface.md`).
// L'état vient du MeshTag du maillage (voir `surface.rs`, `coder_tag`) : saleté (bits 0-5), usure (6-11), hauteur de
// l'origine du maillage au-dessus du sol du véhicule en cm décalés de 2 048 (12-23). Aucun matériau par véhicule.
// Motifs procéduraux dans le repère du maillage : ils restent collés à la caisse quand elle roule, sans UV de plus.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
    mesh_functions::{get_tag, get_local_from_world},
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

fn hachage(x_in: u32) -> u32 {
    var x = x_in;
    x ^= x >> 16u; x *= 0x7feb352du;
    x ^= x >> 15u; x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

fn hachage3(c: vec3<i32>) -> f32 {
    let h = hachage(u32(c.x) ^ hachage(u32(c.y) ^ hachage(u32(c.z))));
    return f32(h & 0x00FFFFFFu) / 16777216.0;
}

// Bruit de valeur 3D, de 0 à 1.
fn bruit3(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hachage3(i), hachage3(i + vec3<i32>(1, 0, 0)), u.x);
    let b = mix(hachage3(i + vec3<i32>(0, 1, 0)), hachage3(i + vec3<i32>(1, 1, 0)), u.x);
    let c = mix(hachage3(i + vec3<i32>(0, 0, 1)), hachage3(i + vec3<i32>(1, 0, 1)), u.x);
    let d = mix(hachage3(i + vec3<i32>(0, 1, 1)), hachage3(i + vec3<i32>(1, 1, 1)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

// Trois octaves : taches (≈ 40 cm), éclaboussures (≈ 10 cm), grain (≈ 2 cm).
fn motif(p: vec3<f32>) -> f32 {
    return bruit3(p * 2.5) * 0.55 + bruit3(p * 9.0) * 0.3 + bruit3(p * 45.0) * 0.15;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    var tag = 2048u << 12u;
@if(VERTEX_OUTPUT_INSTANCE_INDEX) {
    tag = get_tag(in.instance_index);
}
    let salete = f32(tag & 63u) / 63.0;
    let usure = f32((tag >> 6u) & 63u) / 63.0;
    let origine_y = f32(i32((tag >> 12u) & 4095u) - 2048) / 100.0;

    if (salete > 0.0 || usure > 0.0) {
        var local = pbr_input.world_position.xyz;
@if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        local = (get_local_from_world(in.instance_index) * vec4<f32>(pbr_input.world_position.xyz, 1.0)).xyz;
}
        // Hauteur au-dessus du sol du véhicule (origine du maillage + position dans le maillage).
        let h = origine_y + local.y;
        let bas = 1.0 - smoothstep(0.2, 0.95, h);
        let n = motif(local);
        let dessus = smoothstep(0.6, 0.95, pbr_input.world_normal.y);
        let base = pbr_input.material.base_color;

        // Usure : peinture ternie et éclaircie, micro-rayures (rugosité), rouille en bas de caisse.
        var couleur = base.rgb;
        var rugosite = pbr_input.material.perceptual_roughness;
        var metal = pbr_input.material.metallic;
        if (usure > 0.0) {
            let gris = dot(couleur, vec3<f32>(0.299, 0.587, 0.114));
            couleur = mix(couleur, vec3<f32>(gris) * 1.08 + 0.02, usure * 0.35);
            // Micro-rayures : grain fin et sans direction (un motif étiré dessinait des traits verticaux).
            let rayures = smoothstep(0.55, 0.8, bruit3(local * 140.0));
            rugosite = clamp(rugosite + usure * (0.22 + rayures * 0.12), 0.0, 1.0);
            // Rouille : points et bords en bas de caisse, jamais une plaque (essai 1 : la moitié du bas couverte).
            let seuil_rouille = 1.0 - usure * (0.06 + bas * 0.32);
            let rouille = smoothstep(seuil_rouille - 0.04, seuil_rouille + 0.04, n);
            // Albédo linéaire d'oxyde de fer : brun sombre (essai 1 : orange trop vif ; essai 2 : invisible).
            let teinte = mix(vec3<f32>(0.20, 0.08, 0.03), vec3<f32>(0.32, 0.14, 0.05), bruit3(local * 30.0));
            couleur = mix(couleur, teinte, rouille);
            rugosite = mix(rugosite, 0.92, rouille);
            metal = mix(metal, 0.0, rouille);
        }

        // Saleté : film de poussière partout, taches de boue plus couvrantes en bas et sur les faces du dessus.
        if (salete > 0.0) {
            // Projections : montent depuis le bas de caisse, bord doux (essai 1 : taches nettes « camouflage »).
            let couverture = salete * (0.08 + 0.85 * bas);
            let seuil = 1.0 - couverture;
            let tache = smoothstep(seuil - 0.25, seuil + 0.08, n);
            // Film de poussière : léger partout, un peu plus sur les faces du dessus.
            let film = salete * (0.18 + dessus * 0.17);
            // Albédos linéaires : boue sombre, poussière sèche plus claire (essai 1 : 0,30 à 0,42, gris presque blanc ; essai 2 : 0,10 à 0,17, illisible).
            let boue = mix(vec3<f32>(0.14, 0.11, 0.075), vec3<f32>(0.22, 0.17, 0.12), bruit3(local * 18.0));
            let poussiere = vec3<f32>(0.30, 0.26, 0.20);
            let depot = mix(poussiere, boue, smoothstep(0.0, 0.6, tache));
            let part = clamp(max(tache * 0.9, film), 0.0, 1.0);
            couleur = mix(couleur, depot, part);
            rugosite = mix(rugosite, 0.95, part);
            metal = mix(metal, 0.0, part);
            // Vitres et pièces transparentes : la poussière les rend moins transparentes.
            pbr_input.material.base_color.a = mix(base.a, 1.0, part * 0.85);
        }
        pbr_input.material.base_color = vec4<f32>(couleur, pbr_input.material.base_color.a);
        pbr_input.material.perceptual_roughness = rugosite;
        pbr_input.material.metallic = metal;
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

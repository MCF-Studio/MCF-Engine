// Vitres de bâtiment allumées la nuit (C-2026-12-19-E10, `fenetres.rs`). Matériau d'origine + émissif d'une
// fenêtre allumée. Graine : îlot du maillage (UV_1.x) et origine monde de l'instance, ou cellule monde pour un
// mur-rideau (UV_1.y = 1). Les tirages sont les mêmes que dans `fenetres.rs` (toute modification des deux côtés).

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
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
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

struct UniformesVitre {
    etat: vec4<f32>, // part allumée, jour, luminance, inutilisé
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> vitre: UniformesVitre;

const CELLULE: vec3<f32> = vec3<f32>(1.6, 3.2, 1.6);
const COULEUR_2700: vec3<f32> = vec3<f32>(1.0, 0.48, 0.16);
const COULEUR_4000: vec3<f32> = vec3<f32>(1.0, 0.68, 0.42);
const COULEUR_6500: vec3<f32> = vec3<f32>(0.88, 0.92, 1.0);

fn melange32(x: u32) -> u32 {
    let etat = x * 747796405u + 2891336453u;
    let mot = ((etat >> ((etat >> 28u) + 4u)) ^ etat) * 277803737u;
    return (mot >> 22u) ^ mot;
}

fn q(v: f32) -> u32 {
    return bitcast<u32>(i32(floor(v * 10.0 + 0.5)));
}

fn cle_position(p: vec3<f32>) -> u32 {
    return melange32(q(p.x) ^ melange32(q(p.y) ^ melange32(q(p.z))));
}

fn graine_ilot(origine: vec3<f32>, ilot: u32) -> u32 {
    return melange32(cle_position(origine) ^ melange32(ilot));
}

fn graine_cellule(p: vec3<f32>) -> u32 {
    let c = vec3<i32>(floor(p / CELLULE));
    return melange32(bitcast<u32>(c.x) ^ melange32(bitcast<u32>(c.y) ^ melange32(bitcast<u32>(c.z) ^ 0x5bd1e995u)));
}

fn unite(h: u32) -> f32 {
    return f32(h >> 8u) / 16777216.0;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    let part = vitre.etat.x;
    if (part > 0.0) {
        var ilot = 0u;
        var mur_rideau = false;
@if(VERTEX_UVS_B) {
        ilot = u32(max(in.uv_b.x, 0.0) + 0.5);
        mur_rideau = in.uv_b.y > 0.5;
}
        var graine: u32;
        if (mur_rideau) {
            graine = graine_cellule(pbr_input.world_position.xyz);
        } else {
            let origine = get_world_from_local(in.instance_index)[3].xyz;
            graine = graine_ilot(origine, ilot);
        }
        let jour = u32(vitre.etat.y + 0.5);
        if (unite(melange32(graine ^ melange32(jour))) < part) {
            let u = unite(melange32(graine ^ 0x68e31da4u));
            let force = 0.6 + 0.4 * unite(melange32(graine ^ 0xb5297a4du));
            let t = u * u * 2.0;
            var couleur: vec3<f32>;
            if (t < 1.0) {
                couleur = mix(COULEUR_2700, COULEUR_4000, t);
            } else {
                couleur = mix(COULEUR_4000, COULEUR_6500, t - 1.0);
            }
            pbr_input.material.emissive = vec4<f32>(
                pbr_input.material.emissive.rgb + couleur * force * vitre.etat.z,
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
    if ((pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u) {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}

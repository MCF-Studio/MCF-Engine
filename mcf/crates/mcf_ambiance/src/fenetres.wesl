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
const COULEUR_2700: vec3<f32> = vec3<f32>(1.0, 0.40, 0.10);
const COULEUR_3500: vec3<f32> = vec3<f32>(1.0, 0.55, 0.22);
const COULEUR_4000: vec3<f32> = vec3<f32>(1.0, 0.66, 0.38);
const COULEUR_6500: vec3<f32> = vec3<f32>(0.82, 0.90, 1.0);
const PART_FROIDES: f32 = 0.12;
const ETAGE_M: f32 = 3.2;
const RIDEAU_M: f32 = 1.3;
const PART_RIDEAUX: f32 = 0.35;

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

fn fract_pos(x: f32) -> f32 {
    return x - floor(x);
}

// Profondeur dans la fenêtre (même calcul que `profondeur` dans `fenetres.rs`).
fn profondeur(y: f32, s: f32, graine: u32) -> f32 {
    let v = fract_pos(y / ETAGE_M);
    var f = 0.45 + 0.55 * smoothstep(0.05, 0.75, v);
    let r = melange32(graine ^ 0x1b873593u);
    if (unite(r) < PART_RIDEAUX) {
        var x = fract_pos(s / RIDEAU_M);
        if ((r & 1u) == 0u) {
            x = 1.0 - x;
        }
        let bord = 0.3 + 0.4 * unite(melange32(r));
        f *= 0.3 + 0.7 * smoothstep(bord - 0.08, bord + 0.08, x);
    }
    return f;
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
            let force = 0.3 + 0.7 * unite(melange32(graine ^ 0xb5297a4du));
            var couleur: vec3<f32>;
            if (u < 1.0 - PART_FROIDES) {
                couleur = mix(COULEUR_2700, COULEUR_3500, u / (1.0 - PART_FROIDES));
            } else {
                couleur = mix(COULEUR_4000, COULEUR_6500, (u - (1.0 - PART_FROIDES)) / PART_FROIDES);
            }
            // Abscisse le long de la façade : tangente horizontale tirée de la normale.
            let n = pbr_input.world_normal.xz;
            var t = vec2<f32>(1.0, 0.0);
            if (dot(n, n) > 1e-4) {
                t = normalize(vec2<f32>(-n.y, n.x));
            }
            let p = pbr_input.world_position.xyz;
            let fond = profondeur(p.y, dot(p.xz, t), graine);
            pbr_input.material.emissive = vec4<f32>(
                pbr_input.material.emissive.rgb + couleur * force * fond * vitre.etat.z,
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

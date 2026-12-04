import mcf_meteo::routes_peintes::lire_routes;
// Plan de l'éditeur : terrain en aplat (couleurs de sommet, sans éclairage) recouvert par la peinture du sol, une couleur
// par revêtement (`sol_peint.rs`). Même lecture de la carte de peinture que le matériau météo de la 3D, sans bruit :
// le Plan reste net.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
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

struct UniformesPlanPeint {
    peinture: vec4<f32>, // coin x, z du premier texel (m), texels par mètre, 1 si active
    couleurs: array<vec4<f32>, 16>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> plan: UniformesPlanPeint;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var carte_peinture: texture_2d<f32>;

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = pbr_input.world_position.xz;
    let route = lire_routes(p,max(length(dpdx(p)),length(dpdy(p))),0.0,0.0);
    if (route.part > 0.0 && route.surface > 0u) {
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb,route.couleur_plan,route.part),pbr_input.material.base_color.a);
    }
    pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb,vec3<f32>(0.82),route.blanc),pbr_input.material.base_color.a);
    if (plan.peinture.w > 0.5) {
        let f = (pbr_input.world_position.xz - plan.peinture.xy) * plan.peinture.z - 0.5;
        let i0 = vec2<i32>(floor(f));
        let t = fract(f);
        let dims = vec2<i32>(textureDimensions(carte_peinture));
        var couleur = vec3<f32>(0.0);
        var total = 0.0;
        for (var k = 0; k < 4; k++) {
            let o = vec2<i32>(k & 1, k >> 1u);
            let c = clamp(i0 + o, vec2<i32>(0), dims - vec2<i32>(1));
            let v = textureLoad(carte_peinture, c, 0).rg;
            let code = u32(round(v.r * 255.0));
            let w = select(1.0 - t.x, t.x, o.x == 1) * select(1.0 - t.y, t.y, o.y == 1) * v.g;
            if (code == 0u || code > 16u || w <= 0.0) {
                continue;
            }
            couleur += plan.couleurs[code - 1u].rgb * w;
            total += w;
        }
        if (total > 1e-3) {
            let a = smoothstep(0.25, 0.75, total);
            pbr_input.material.base_color = vec4<f32>(
                mix(pbr_input.material.base_color.rgb, couleur / total, a),
                pbr_input.material.base_color.a,
            );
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

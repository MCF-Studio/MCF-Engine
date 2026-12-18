// Cuisson des imposteurs (`imposteurs.rs`) : écrit la normale du modèle (repère du modèle : les primitives sont
// posées sans rotation de plus), codée 0..1, au lieu de la couleur. Même découpe alpha et même règle de double
// face que le `StandardMaterial` du modèle.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
    forward_io::{VertexOutput, FragmentOutput},
};

@fragment
fn fragment(entree: VertexOutput, @builtin(front_facing) face_avant: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(entree, face_avant);
    pbr.material.base_color = alpha_discard(pbr.material.flags, pbr.material.alpha_cutoff, pbr.material.base_color);
    var sortie: FragmentOutput;
    sortie.color = vec4<f32>(normalize(pbr.N) * 0.5 + 0.5, 1.0);
    return sortie;
}

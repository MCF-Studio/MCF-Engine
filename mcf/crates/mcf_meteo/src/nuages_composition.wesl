// Composition des nuages sur l'image HDR (au début de la passe transparente). Mélange réglé dans `nuages.rs` :
// couleur = nuages + transmittance × image.
//
// La texture est déjà à la taille de la vue, agrandie en tenant compte de la profondeur
// (`nuages_agrandissement.wesl`) : une seule lecture, sans filtre. Un filtre ici étalerait de nouveau les bords
// des objets au premier plan (liseré autour d'un mât).

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var nuages: texture_2d<f32>;
@group(0) @binding(1) var echantillonneur: sampler;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return textureSampleLevel(nuages, echantillonneur, in.uv, 0.0);
}

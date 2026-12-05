// Composition des nuages sur l'image HDR (au début de la passe transparente). Mélange réglé dans `nuages.rs` :
// couleur = nuages + transmittance × image.
//
// La texture est déjà à la taille de la vue, agrandie en tenant compte de la profondeur
// (`nuages_agrandissement.wesl`) : une seule lecture, sans filtre. Un filtre ici étalerait de nouveau les bords
// des objets au premier plan (liseré autour d'un mât).
//
// Avec le MSAA, le shader tourne par échantillon : un échantillon d'une autre profondeur que l'échantillon 0
// (bit du masque) prend la valeur filtrée pour sa propre profondeur. La passe transparente a la profondeur pour
// attache : on ne peut pas la lire ici, l'agrandissement a fait le tri avant.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var nuages: texture_2d<f32>;
@group(0) @binding(1) var echantillonneur: sampler;
@if(MULTISAMPLED)
@group(0) @binding(2) var nuages_autre: texture_2d<f32>;
@if(MULTISAMPLED)
@group(0) @binding(3) var masque: texture_2d<u32>;

@if(MULTISAMPLED)
@fragment
fn fragment(in: FullscreenVertexOutput, @builtin(sample_index) s: u32) -> @location(0) vec4<f32> {
    let taille = vec2<i32>(textureDimensions(nuages));
    let q = clamp(vec2<i32>(in.uv * vec2<f32>(taille)), vec2(0), taille - 1);
    if (textureLoad(masque, q, 0).r & (1u << s)) != 0u {
        return textureLoad(nuages_autre, q, 0);
    }
    return textureLoad(nuages, q, 0);
}

@else
@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return textureSampleLevel(nuages, echantillonneur, in.uv, 0.0);
}

//! [MCF] Agrandit la brume volumétrique calculée en demi-résolution (`VolumetricFogHalfResolution`).
//!
//! Le texel `t` de la demi-résolution a parcouru le rayon du pixel `2 t` de la vue (en haut à gauche de son
//! bloc 2×2). Un pixel pair en X et en Y reprend donc son texel tel quel. Les autres pixels mélangent les
//! texels voisins (poids bilinéaires) en écartant ceux dont la profondeur diffère : la brume calculée derrière
//! un tronc ne déborde pas sur le tronc. Si tous les voisins s'écartent, le pixel prend le voisin de
//! profondeur la plus proche.
//!
//! La sortie est mélangée sur la vue comme en pleine résolution : couleur prémultipliée, `1 − opacité`.
//!
//! Caméra qui n'occupe qu'un rectangle de la cible (vue 3D de l'éditeur) : la passe tourne dans ce rectangle
//! (`set_viewport`). Les coordonnées de la demi-résolution sont locales au rectangle, celles de la profondeur
//! sont celles de la cible. Le pixel local vient des `uv` du triangle plein écran (0 à 1 sur le rectangle) et de
//! leurs dérivées (1 / taille du rectangle) : aucune liaison de plus.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var fog_texture: texture_2d<f32>;

@if(MULTISAMPLED)
@group(0) @binding(1) var depth_texture: texture_depth_multisampled_2d;
@else
@group(0) @binding(1) var depth_texture: texture_depth_2d;

/// Poids d'un voisin × `2^(−écart relatif de profondeur × DEPTH_SHARPNESS)` : écart 1 % → × 0,64, 10 % → × 0,012.
const DEPTH_SHARPNESS: f32 = 64.0;

fn depth_at(pixel: vec2<i32>) -> f32 {
    return textureLoad(depth_texture, pixel, 0);
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    // Pixel de la cible, et pixel local au rectangle de la caméra : uv = (local + 0,5) / taille.
    let pixel = vec2<i32>(floor(in.position.xy));
    let size = 1.0 / abs(vec2(dpdxFine(in.uv.x), dpdyFine(in.uv.y)));
    let local = vec2<i32>(floor(in.uv * size));
    let origin = pixel - local;
    let full_max = vec2<i32>(textureDimensions(depth_texture)) - vec2(1);
    let half_max = vec2<i32>(textureDimensions(fog_texture)) - vec2(1);

    // Profondeur du dispositif (Z inversé : 0 = infini). L'écart relatif `|z1 − z2| / max(z1, z2)` vaut
    // `|d1 − d2| / max(d1, d2)` en perspective, et 0 entre deux pixels de ciel.
    let depth = depth_at(pixel);

    let base = local / vec2(2);
    let fraction = vec2<f32>(local - base * 2) * 0.5;

    var sum = vec4(0.0);
    var total_weight = 0.0;
    var nearest = vec4(0.0);
    var nearest_difference = 3.402823e+38;

    for (var j = 0; j < 2; j += 1) {
        for (var i = 0; i < 2; i += 1) {
            let bilinear = select(1.0 - fraction.x, fraction.x, i == 1) *
                select(1.0 - fraction.y, fraction.y, j == 1);
            if (bilinear <= 0.0) {
                continue;
            }
            let texel = min(base + vec2(i, j), half_max);
            let texel_depth = depth_at(min(origin + texel * 2, full_max));
            let difference = abs(texel_depth - depth) / max(max(texel_depth, depth), 1e-7);
            let fog = textureLoad(fog_texture, texel, 0);
            let weight = bilinear * exp2(-difference * DEPTH_SHARPNESS);
            sum += fog * weight;
            total_weight += weight;
            if (difference < nearest_difference) {
                nearest_difference = difference;
                nearest = fog;
            }
        }
    }

    if (total_weight < 1e-4) {
        return nearest;
    }
    return sum / total_weight;
}

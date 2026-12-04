import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Objectif { gouttes: array<vec4<f32>, 8>, zone: vec4<f32>, forme: vec4<f32> }
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var filtre: sampler;
@group(0) @binding(2) var<uniform> objectif: Objectif;

@fragment
fn fragment(entree: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let uv = entree.uv;
    let local = (uv - objectif.zone.xy) / max(objectif.zone.zw - objectif.zone.xy, vec2<f32>(0.0001));
    var decalage = vec2<f32>(0.0);
    var reflet = 0.0;
    if all(local >= vec2<f32>(0.0)) && all(local <= vec2<f32>(1.0)) {
        for (var i = 0u; i < 8u; i += 1u) {
            let g = objectif.gouttes[i];
            if g.w <= 0.0 { continue; }
            let p = (local - g.xy) * vec2<f32>(objectif.forme.x, 0.8) / max(g.z, 0.001);
            let r = length(p);
            let bord = 1.0 - smoothstep(0.85, 1.0, r);
            let vie = smoothstep(0.0, 0.8, g.w);
            decalage += p * (1.0 - r * r) * bord * vie * 0.004;
            reflet += pow(max(0.0, 1.0 - length(p - vec2<f32>(-0.35, -0.4)) * 4.0), 2.0) * bord * vie * 0.08;
        }
    }
    let couleur = textureSampleLevel(image, filtre, clamp(uv + decalage, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    return vec4<f32>(couleur.rgb + vec3<f32>(reflet), couleur.a);
}

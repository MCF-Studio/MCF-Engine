// Gouttes sur l'objectif (voir `gouttes.rs`). Chaque goutte est une petite lentille : elle montre l'image autour
// d'elle, inversée et floue (une goutte collée à l'objectif est hors de la mise au point), avec un bord sombre et
// un reflet. Les grosses gouttes qui glissent laissent une traînée mince, légèrement réfractante.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Objectif {
    gouttes: array<vec4<f32>, 24>,
    trainees: array<vec4<f32>, 24>,
    zone: vec4<f32>,
    forme: vec4<f32>,
}
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var filtre: sampler;
@group(0) @binding(2) var<uniform> objectif: Objectif;

// Lecture floue (5 lectures en croix) autour de `uv`, rayon `r` en uv.
fn flou(uv: vec2<f32>, r: vec2<f32>) -> vec3<f32> {
    var c = textureSampleLevel(image, filtre, uv, 0.0).rgb * 0.4;
    c += textureSampleLevel(image, filtre, uv + vec2(r.x, 0.0), 0.0).rgb * 0.15;
    c += textureSampleLevel(image, filtre, uv - vec2(r.x, 0.0), 0.0).rgb * 0.15;
    c += textureSampleLevel(image, filtre, uv + vec2(0.0, r.y), 0.0).rgb * 0.15;
    c += textureSampleLevel(image, filtre, uv - vec2(0.0, r.y), 0.0).rgb * 0.15;
    return c;
}

@fragment
fn fragment(entree: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let uv = entree.uv;
    let base = textureSampleLevel(image, filtre, uv, 0.0);
    let taille_zone = max(objectif.zone.zw - objectif.zone.xy, vec2<f32>(0.0001));
    let local = (uv - objectif.zone.xy) / taille_zone;
    if any(local < vec2<f32>(0.0)) || any(local > vec2<f32>(1.0)) {
        return base;
    }
    let aspect = max(objectif.forme.x, 0.01);
    // Passage des coordonnées locales (y = hauteur de la vue) aux uv de l'image.
    let vers_uv = taille_zone * vec2<f32>(1.0 / aspect, 1.0);

    var couleur = base.rgb;
    for (var i = 0u; i < 24u; i += 1u) {
        let g = objectif.gouttes[i];
        if g.w <= 0.0 {
            continue;
        }
        let t = objectif.trainees[i];
        let vie = smoothstep(0.0, 0.6, g.w) * smoothstep(0.0, 0.15, t.z - g.w + 0.02);
        // Repère de la goutte, en rayons ; un peu plus haute que large quand elle glisse.
        var p = (local - g.xy) * vec2<f32>(aspect, 1.0) / max(g.z, 0.001);
        if t.y > 0.0 {
            p.y *= 0.85;
        }
        // Contour irrégulier (graine) : une goutte n'est jamais un disque parfait.
        let angle = atan2(p.y, p.x);
        let r = length(p) * (1.0 + 0.07 * sin(angle * 3.0 + t.w * 40.0) + 0.04 * sin(angle * 5.0 + t.w * 17.0));
        if r < 1.0 {
            let masque = (1.0 - smoothstep(0.82, 1.0, r)) * vie;
            // Lentille : on lit l'image autour de la goutte, inversée (−p), sur 4 rayons (forte courbure).
            let lu = clamp(g.xy * taille_zone + objectif.zone.xy - p * g.z * 4.0 * vers_uv, vec2(0.0), vec2(1.0));
            var dedans = flou(lu, g.z * 0.5 * vers_uv);
            // Bord : la goutte renvoie peu de lumière vers l'objectif (anneau sombre), centre un peu plus clair ;
            // fin liseré clair en bas (lumière concentrée par la lentille).
            let bord = smoothstep(0.5, 0.97, r);
            dedans *= mix(1.15, 0.3, bord);
            let caustique = smoothstep(0.7, 0.9, r) * (1.0 - smoothstep(0.9, 1.0, r)) * saturate(p.y * 1.5);
            dedans += dedans * caustique * 1.5;
            // Reflet du ciel en haut à gauche.
            let reflet = pow(max(0.0, 1.0 - length(p - vec2<f32>(-0.32, -0.42)) * 3.0), 2.0);
            dedans += vec3(reflet) * (0.5 + 0.3 * dot(base.rgb, vec3(0.33)));
            couleur = mix(couleur, dedans, masque);
        } else if t.y > 0.0 && local.y < g.y && local.y > t.x {
            // Traînée au-dessus d'une goutte qui glisse : film d'eau mince qui sèche par le haut.
            let dx = (local.x - g.x) * aspect / max(g.z * 0.3, 0.0005);
            let long = max(g.y - t.x, 0.0001);
            let h = (g.y - local.y) / long; // 0 contre la goutte, 1 en haut de la traînée
            let largeur = 1.0 - smoothstep(0.5, 1.0, abs(dx));
            let force = largeur * (1.0 - h) * vie * 0.8;
            if force > 0.0 {
                let decale = uv + vec2<f32>(dx * g.z * 0.25, 0.0) * vers_uv;
                let film = textureSampleLevel(image, filtre, clamp(decale, vec2(0.0), vec2(1.0)), 0.0).rgb;
                couleur = mix(couleur, film * (1.0 - 0.18 * abs(dx)), force);
            }
        }
    }
    return vec4<f32>(couleur, base.a);
}

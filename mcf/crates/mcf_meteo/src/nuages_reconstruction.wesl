// Reconstruction temporelle des nuages (demi résolution de l'écran). La marche n'a calculé qu'un pixel par bloc
// 2 × 2 à cette image ; pour les trois autres, on reprend l'image précédente au même point du monde (rayon
// courant × distance moyenne des nuages du bloc, reprojeté avec la matrice de l'image précédente), bornée par
// les valeurs fraîches du voisinage 3 × 3 de blocs (rejet des historiques périmés : objets qui passent,
// nuages qui changent, zones découvertes). Le motif fait le tour du bloc en 4 images.
//
// Bornes guidées par la profondeur (retour d'Aroun, 2026-12-05, liseré clair autour des voiles sous un ciel
// d'orage) : seuls les blocs frais marchés à une profondeur de scène proche de celle du pixel servent de bornes.
// Sinon, au bord d'une voile qui bouge à l'écran, un pixel de ciel gardait l'historique « voile, pas de nuage »
// (transmittance 1) : les blocs voisins de la voile élargissaient les bornes jusqu'à lui. Sous des nuages clairs,
// l'écart se voyait peu ; sous des nuages sombres et denses, il laisse voir le ciel clair de l'atmosphère.

import bevy_render::view::View;

struct ParamsReprojection {
    precedente: mat4x4<f32>,
    taille_cible: vec2<u32>,
    decalage: vec2<u32>,
    pas: u32,
    valide: u32,
    face_ciel: u32,
    r1: u32,
};

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> r: ParamsReprojection;
@group(0) @binding(2) var frais: texture_2d<f32>;
// r = distance moyenne des nuages du bloc, g = distance de la scène utilisée par la marche (1e9 : ciel).
@group(0) @binding(3) var distance_frais: texture_2d<f32>;
@group(0) @binding(4) var historique: texture_2d<f32>;
@group(0) @binding(5) var echantillonneur: sampler;
@group(0) @binding(6) var sortie: texture_storage_2d<rgba16float, write>;
@if(MULTISAMPLED)
@group(0) @binding(7) var profondeur: texture_depth_multisampled_2d;
@else
@group(0) @binding(7) var profondeur: texture_depth_2d;

// Écart toléré entre la profondeur d'un bloc et celle du pixel, en logarithme de la distance (≈ 16 %).
const SEUIL_LOG: f32 = 0.15;

fn monde_depuis_ndc(ndc: vec3<f32>) -> vec3<f32> {
    let w = view.world_from_clip * vec4(ndc, 1.0);
    return w.xyz / w.w;
}

// Distance de la scène pour le pixel `pixel` de la cible : exactement le calcul de `marcher`
// (`nuages_marche.wesl`) : profondeur la plus proche de l'empreinte 2 × 2, 1e9 pour le ciel.
fn distance_scene(pixel: vec2<u32>) -> f32 {
    let uv = (vec2<f32>(pixel) + 0.5) / vec2<f32>(r.taille_cible);
    let debut_vue = vec2<i32>(view.viewport.xy);
    let fin_vue = debut_vue + max(vec2<i32>(view.viewport.zw), vec2(1)) - 1;
    let p0 = vec2<i32>(floor(view.viewport.xy + uv * view.viewport.zw - 0.5));
    var prof = 0.0;
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            prof = max(prof, textureLoad(profondeur, clamp(p0 + vec2(i, j), debut_vue, fin_vue), 0));
        }
    }
    if prof <= 0.0 {
        return 1e9;
    }
    let ndc = vec3(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, prof);
    return length(monde_depuis_ndc(ndc) - view.world_position);
}

fn log_distance(d: f32) -> f32 {
    return log(clamp(d, 1e-3, 1e9));
}

@compute @workgroup_size(8, 8, 1)
fn reconstruire(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= r.taille_cible) {
        return;
    }
    let taille_frais = vec2<i32>(textureDimensions(frais));
    let bloc = min(vec2<i32>(id.xy / r.pas), taille_frais - 1);
    let f = textureLoad(frais, bloc, 0);
    let marche = min(vec2<u32>(bloc) * r.pas + r.decalage, r.taille_cible - 1u);
    if r.pas == 1u || all(id.xy == marche) {
        textureStore(sortie, id.xy, f);
        return;
    }

    // Bornes : blocs frais voisins marchés à une profondeur proche de celle du pixel ; en repli, le bloc dont la
    // profondeur ressemble le plus.
    let log_pixel = log_distance(distance_scene(id.xy));
    var mini = vec4(1e9);
    var maxi = vec4(-1e9);
    var semblables = 0u;
    var meilleur = f;
    var ecart_meilleur = 1e9;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let b = clamp(bloc + vec2(i, j), vec2(0), taille_frais - 1);
            let v = textureLoad(frais, b, 0);
            let ecart = abs(log_distance(textureLoad(distance_frais, b, 0).g) - log_pixel);
            if ecart < ecart_meilleur {
                ecart_meilleur = ecart;
                meilleur = v;
            }
            if ecart < SEUIL_LOG {
                mini = min(mini, v);
                maxi = max(maxi, v);
                semblables += 1u;
            }
        }
    }
    if r.valide == 0u || semblables == 0u {
        textureStore(sortie, id.xy, meilleur);
        return;
    }

    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(r.taille_cible);
    let ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let loin = view.world_from_clip * vec4(ndc, 1.0, 1.0);
    let dir = normalize(loin.xyz / loin.w - view.world_position);
    let distance = textureLoad(distance_frais, bloc, 0).r;
    let monde = view.world_position + dir * distance;
    let clip = r.precedente * vec4(monde, 1.0);
    if clip.w <= 1e-6 {
        textureStore(sortie, id.xy, meilleur);
        return;
    }
    let ndc_p = clip.xy / clip.w;
    let uv_p = vec2(ndc_p.x * 0.5 + 0.5, 0.5 - ndc_p.y * 0.5);
    if any(uv_p < vec2(0.0)) || any(uv_p > vec2(1.0)) {
        textureStore(sortie, id.xy, meilleur);
        return;
    }
    let h = textureSampleLevel(historique, echantillonneur, uv_p, 0.0);
    textureStore(sortie, id.xy, clamp(h, mini, maxi));
}

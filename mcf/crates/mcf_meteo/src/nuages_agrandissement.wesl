// Agrandissement des nuages (demi résolution reconstruite → pleine résolution de la vue), guidé par la profondeur.
//
// Pourquoi : la marche s'arrête devant la géométrie à la profondeur la PLUS PROCHE de l'empreinte de chaque texel
// (2 × 2 pixels à l'échelle 0,5). Au bord d'un mât ou d'une voile, le texel prend « objet proche, pas de nuage ».
// Un agrandissement qui ignore la profondeur (bilinéaire, tente) étale ce texel sur les pixels de ciel voisins :
// un liseré sans nuage autour de l'objet (et l'inverse : du nuage étalé sur l'objet). Retour d'Aroun, 2026-12-05.
//
// Ici : même filtre en tente 3 × 3 texels que l'ancienne composition (efface le motif de la reconstruction), mais
// chaque texel est pondéré par la ressemblance entre SA profondeur (celle que la marche a utilisée) et celle du
// pixel (filtre bilatéral). Si aucun texel ne ressemble au pixel (objet plus fin qu'un texel), on prend le texel
// le plus ressemblant. Les profondeurs des texels de la tuile sont lues une fois par groupe (mémoire partagée).
//
// Avec le MSAA, la composition se fait par échantillon : un pixel au bord d'une voile mêle des échantillons de
// voile et de ciel. Le filtre suit l'échantillon 0 ; pour les échantillons d'une autre profondeur, une seconde
// valeur filtrée avec LEUR profondeur est écrite dans `sortie_autre`, et `sortie_masque` dit quels échantillons
// la prennent. Sans cela, il restait un liseré clair d'un pixel autour des voiles sous un ciel d'orage sombre.

import bevy_render::view::View;

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var nuages: texture_2d<f32>;
@if(MULTISAMPLED)
@group(0) @binding(2) var profondeur: texture_depth_multisampled_2d;
@else
@group(0) @binding(2) var profondeur: texture_depth_2d;
@group(0) @binding(3) var sortie: texture_storage_2d<rgba16float, write>;
@if(MULTISAMPLED)
@group(0) @binding(4) var sortie_autre: texture_storage_2d<rgba16float, write>;
@if(MULTISAMPLED)
@group(0) @binding(5) var sortie_masque: texture_storage_2d<r32uint, write>;

// Tuile de 8 × 8 pixels : à l'échelle ≤ 1, ses texels de nuages tiennent dans 12 × 12 (8 + bords + arrondis).
const COTE_TUILE: i32 = 12;
var<workgroup> texels: array<vec4<f32>, 144>;
var<workgroup> distances: array<f32, 144>;

// Écart toléré entre profondeurs, en logarithme de la distance : 0,08 ≈ 8 % de distance relative.
const SIGMA_LOG: f32 = 0.08;
// Distance donnée au ciel (profondeur nulle en Z inversé) : plus loin que toute géométrie.
const DISTANCE_CIEL: f32 = 1.0e7;
// Écart (logarithme de la distance) au-delà duquel un échantillon MSAA prend la seconde valeur (≈ 10 %).
const SEUIL_ECHANTILLON: f32 = 0.1;

fn lire_profondeur(c: vec2<i32>) -> f32 {
    return textureLoad(profondeur, c, 0);
}

// Distance le long de l'axe de vue d'un point de profondeur `prof` au pixel `c` (coordonnées de la cible entière).
fn distance_vue(c: vec2<f32>, prof: f32) -> f32 {
    if prof <= 0.0 {
        return DISTANCE_CIEL;
    }
    let uv = (c - view.viewport.xy) / max(view.viewport.zw, vec2(1.0));
    let ndc = vec4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, prof, 1.0);
    let v = view.view_from_clip * ndc;
    return clamp(-v.z / v.w, 1.0e-3, DISTANCE_CIEL);
}

// Profondeur que la marche a utilisée pour le texel `t` : la plus proche (max en Z inversé) des 2 × 2 pixels de
// son empreinte, calculée comme dans `nuages_marche.wesl` (`marcher`).
fn distance_texel(t: vec2<i32>, taille_nuages: vec2<f32>) -> f32 {
    let debut_vue = vec2<i32>(view.viewport.xy);
    let fin_vue = debut_vue + max(vec2<i32>(view.viewport.zw), vec2(1)) - 1;
    let uv = (vec2<f32>(t) + 0.5) / taille_nuages;
    let p0 = vec2<i32>(floor(view.viewport.xy + uv * view.viewport.zw - 0.5));
    var prof = 0.0;
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            prof = max(prof, lire_profondeur(clamp(p0 + vec2(i, j), debut_vue, fin_vue)));
        }
    }
    let centre = clamp(vec2<f32>(p0) + 1.0, vec2<f32>(debut_vue), vec2<f32>(fin_vue));
    return distance_vue(centre, prof);
}

fn chapeau(x: f32) -> f32 {
    return max(0.0, 1.0 - abs(x));
}

// Tente 3 × 3 : moyenne de deux lectures bilinéaires à ± un demi texel (comme l'ancienne composition), chaque
// texel pondéré par la ressemblance de sa profondeur avec `log_cible`.
fn filtrer(c: vec2<f32>, base: vec2<i32>, origine: vec2<i32>, log_cible: f32) -> vec4<f32> {
    var somme = vec4(0.0);
    var poids = 0.0;
    var meilleur = vec4(0.0, 0.0, 0.0, 1.0);
    var ecart_meilleur = 1.0e9;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let t = base + vec2(i, j);
            let k_ = vec2<f32>(t);
            let w_spatial = 0.5 * (chapeau(c.x - 1.0 - k_.x) + chapeau(c.x - k_.x))
                * 0.5 * (chapeau(c.y - 1.0 - k_.y) + chapeau(c.y - k_.y));
            if w_spatial <= 0.0 {
                continue;
            }
            let local = clamp(t - origine, vec2(0), vec2(COTE_TUILE - 1));
            let indice = local.y * COTE_TUILE + local.x;
            let ecart = abs(log(distances[indice]) - log_cible);
            let w = w_spatial * exp(-0.5 * (ecart * ecart) / (SIGMA_LOG * SIGMA_LOG));
            somme += w * texels[indice];
            poids += w;
            if ecart < ecart_meilleur {
                ecart_meilleur = ecart;
                meilleur = texels[indice];
            }
        }
    }
    if poids > 1.0e-4 {
        return somme / poids;
    }
    return meilleur;
}

// MSAA : échantillons dont la profondeur s'écarte de celle de l'échantillon 0 (bit `s` du masque), et valeur
// filtrée pour le plus éloigné d'entre eux (deux surfaces par pixel suffisent au bord d'un objet).
@if(MULTISAMPLED)
fn echantillons(q: vec2<i32>, pixel: vec2<i32>, c: vec2<f32>, base: vec2<i32>, origine: vec2<i32>,
    log_pixel: f32, valeur: vec4<f32>) {
    let n = i32(textureNumSamples(profondeur));
    var masque = 0u;
    var log_autre = log_pixel;
    var ecart_max = 0.0;
    for (var s = 1; s < n; s++) {
        let l = log(distance_vue(vec2<f32>(pixel) + 0.5, textureLoad(profondeur, pixel, s)));
        let ecart = abs(l - log_pixel);
        if ecart > SEUIL_ECHANTILLON {
            masque |= 1u << u32(s);
            if ecart > ecart_max {
                ecart_max = ecart;
                log_autre = l;
            }
        }
    }
    var autre = valeur;
    if masque != 0u {
        autre = filtrer(c, base, origine, log_autre);
    }
    textureStore(sortie_autre, q, autre);
    textureStore(sortie_masque, q, vec4(masque, 0u, 0u, 0u));
}

@else
fn echantillons(q: vec2<i32>, pixel: vec2<i32>, c: vec2<f32>, base: vec2<i32>, origine: vec2<i32>,
    log_pixel: f32, valeur: vec4<f32>) {
}

@compute @workgroup_size(8, 8, 1)
fn agrandir(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(local_invocation_index) rang: u32,
    @builtin(workgroup_id) groupe: vec3<u32>,
) {
    let taille_sortie = vec2<i32>(textureDimensions(sortie));
    let taille_n = vec2<i32>(textureDimensions(nuages));
    let taille_nuages = vec2<f32>(taille_n);
    let echelle = taille_nuages / vec2<f32>(taille_sortie);

    // Premier texel utile de la tuile : position continue du premier pixel, moins le rayon de la tente.
    let premier = vec2<f32>(groupe.xy * 8u) + 0.5;
    let origine = vec2<i32>(floor(premier * echelle)) - 1;

    // Remplissage de la tuile partagée (144 texels pour 64 fils).
    for (var k = i32(rang); k < COTE_TUILE * COTE_TUILE; k += 64) {
        let t = clamp(origine + vec2(k % COTE_TUILE, k / COTE_TUILE), vec2(0), taille_n - 1);
        texels[k] = textureLoad(nuages, t, 0);
        distances[k] = distance_texel(t, taille_nuages);
    }
    workgroupBarrier();

    let q = vec2<i32>(id.xy);
    if any(q >= taille_sortie) {
        return;
    }
    let pixel = vec2<i32>(view.viewport.xy) + q;
    let log_pixel = log(distance_vue(vec2<f32>(pixel) + 0.5, lire_profondeur(pixel)));
    let c = (vec2<f32>(q) + 0.5) * echelle;
    let base = vec2<i32>(floor(c));
    let valeur = filtrer(c, base, origine, log_pixel);
    textureStore(sortie, q, valeur);
    echantillons(q, pixel, c, base, origine, log_pixel, valeur);
}

// Lots instanciés de la végétation lointaine (N3-2, `instances.rs`) : un appel de dessin par (chunk, maillage,
// matériau). Chaque instance porte sa pose (3 lignes d'une matrice affine, repère monde) et sa bande de distance
// (mêmes valeurs qu'une `VisibilityRange` : x..y = fondu d'entrée, z..w = fondu de sortie). Le tramage du fondu
// suit celui de Bevy (`mesh_functions::get_visibility_range_dither_level`, `pbr_functions::visibility_range_dither`) :
// le niveau proche (entités de Bevy) et le lot se croisent sans trou.
// Éclairage : celui du StandardMaterial (`apply_pbr_lighting`, brouillard), sans carte de normales ni effets météo.
// Variante IMPOSTEUR (N3-3, `imposteurs.rs`) : le maillage est un carré unité (x, y dans ±0,5) tourné vers la caméra
// autour de l'axe vertical ; le fragment lit l'atlas des 8 angles (couleur + normale du modèle), fond les deux
// angles voisins et éclaire avec le même chemin que les autres lots.

import bevy_pbr::render::{
    mesh_view_bindings::{view, globals},
    pbr_types::{pbr_input_new, STANDARD_MATERIAL_FLAGS_DOUBLE_SIDED_BIT, STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing, prepare_world_normal, calculate_view},
    mesh_types::{MESH_FLAGS_SHADOW_RECEIVER_BIT, MESH_FLAGS_TRANSMITTED_SHADOW_RECEIVER_BIT},
    view_transformations::position_world_to_clip,
};

struct Materiau {
    couleur: vec4<f32>,
    // x : seuil de découpe alpha (0 = opaque), y : rugosité perçue, z : métal, w : transmission diffuse.
    params: vec4<f32>,
    // x : 1 = double face (pas d'élimination), y : réflectance, z : 1 = normale retournée sur la face arrière
    // (0 : feuillage à normales sphériques, même règle que `StandardMaterial` sans `double_sided`),
    // w : vent (herbe dense, V5) : déplacement (m) d'un sommet à 1 m de hauteur du modèle, 0 = pas de vent.
    params2: vec4<f32>,
    // Imposteur : x = côté du carré (m, échelle 1), yzw = centre du carré dans le repère du modèle.
    imposteur: vec4<f32>,
};

@group(3) @binding(0) var<uniform> materiau: Materiau;
@group(3) @binding(1) var texture_couleur: texture_2d<f32>;
@group(3) @binding(2) var echantillonneur: sampler;
@group(3) @binding(3) var texture_normales: texture_2d<f32>;

// Angles d'un imposteur (tuiles de l'atlas, de gauche à droite).
const TUILES: f32 = 8.0;
const TAU: f32 = 6.283185307;

struct Entree {
    @location(0) position: vec3<f32>,
    @if(VERTEX_NORMALS)
    @location(1) normale: vec3<f32>,
    @if(VERTEX_UVS_A)
    @location(2) uv: vec2<f32>,
    @if(VERTEX_COLORS)
    @location(5) couleur: vec4<f32>,
    // Instance : lignes de la matrice monde ← local (xyz : 3 × 3, w : translation), puis bande de distance.
    @location(8) ligne_x: vec4<f32>,
    @location(9) ligne_y: vec4<f32>,
    @location(10) ligne_z: vec4<f32>,
    @location(11) bande: vec4<f32>,
};

struct Sortie {
    @builtin(position) position: vec4<f32>,
    @location(0) monde: vec4<f32>,
    @location(1) normale: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) couleur: vec4<f32>,
    @location(4) @interpolate(flat) tramage: i32,
    // Imposteur : tuiles des deux angles voisins (x, y) et part du second (z) ; rotation du modèle (colonnes).
    @location(5) @interpolate(flat) tuiles: vec3<f32>,
    @location(6) @interpolate(flat) rot_x: vec3<f32>,
    @location(7) @interpolate(flat) rot_y: vec3<f32>,
    @location(8) @interpolate(flat) rot_z: vec3<f32>,
};

// Niveau de tramage de l'instance (−16 ou 16 : hors bande ; 0 : pleine), formule de Bevy.
fn niveau_tramage(distance: f32, bande: vec4<f32>) -> i32 {
    let apres = distance >= bande.z;
    let decalage = select(-16, 0, apres);
    let bornes = select(bande.xy, bande.zw, apres);
    // Fondu de largeur nulle (début de la première bande) : pas de division par zéro.
    let largeur = max(bornes.y - bornes.x, 1e-4);
    let niveau = i32(round(clamp((distance - bornes.x) / largeur, 0.0, 1.0) * 16.0));
    return decalage + niveau;
}

const SEUILS_TRAMAGE: vec4<u32> = vec4(
    0x0a020800u,
    0x060e040cu,
    0x09010b03u,
    0x050d070fu
);

fn tramer(frag_coord: vec4<f32>, niveau: i32, sortie_seule: bool) {
    if (niveau == 0) {
        return;
    }
    if (niveau <= -16 || niveau >= 16) {
        discard;
    }
    let pixel = vec2<u32>(floor(frag_coord.xy));
    let coords = pixel % 4u;
    var rang = (SEUILS_TRAMAGE[coords.y] >> (coords.x * 8u)) & 0xffu;
    // Dernière bande uniquement. Permuter les 16 rangs par carré de 4 × 4
    // casse la grille périodique sans bruit temporel ni changement de couverture.
    // Les fondus croisés gardent exactement les seuils complémentaires de Bevy.
    if (sortie_seule && niveau > 0) {
        let bloc = pixel / 4u;
        let h = (bloc.x * 0x9e3779b9u) ^ (bloc.y * 0x85ebca6bu);
        rang = rang ^ (((h ^ (h >> 16u)) * 0x7feb352du) >> 28u);
    }
    let seuil = i32(rang);
    if ((niveau >= 0 && niveau + seuil >= 16) || (niveau < 0 && 1 + niveau + seuil <= 0)) {
        discard;
    }
}

// Vent de l'herbe dense (V5) : balancement horizontal d'un sommet à la hauteur `hauteur` (repère du modèle), pied
// fixe (carré de la hauteur). Phase tirée de la position de l'instance (les touffes ne bougent pas ensemble), rafale
// lente qui passe sur le terrain. Pas de vent si `materiau.params2.w` vaut 0.
fn balancement(origine: vec3<f32>, hauteur: f32) -> vec3<f32> {
    let amplitude = materiau.params2.w;
    if (amplitude <= 0.0 || hauteur <= 0.0) {
        return vec3<f32>(0.0);
    }
    let t = globals.time;
    let phase = dot(origine.xz, vec2<f32>(0.37, 0.53));
    let rafale = 0.65 + 0.35 * sin(t * 0.6 - origine.x * 0.045 - origine.z * 0.03);
    let h2 = hauteur * hauteur;
    let dx = sin(t * 1.9 + phase) * rafale;
    let dz = 0.5 * cos(t * 1.4 + phase * 1.3) * rafale;
    return vec3<f32>(dx, 0.0, dz) * (amplitude * h2);
}

@if(!IMPOSTEUR)
@vertex
fn vertex(e: Entree) -> Sortie {
    var s: Sortie;
    let origine = vec3<f32>(e.ligne_x.w, e.ligne_y.w, e.ligne_z.w);
    let niveau = niveau_tramage(length(view.lod_view_world_position.xyz - origine), e.bande);
    s.tramage = niveau;
    if (niveau <= -16 || niveau >= 16) {
        // Instance hors de sa bande : sommet hors du volume de vue, le triangle n'est pas tramé.
        s.position = vec4<f32>(0.0, 0.0, -2.0, 1.0);
        return s;
    }
    let p = vec4<f32>(e.position, 1.0);
    var monde = vec3<f32>(dot(e.ligne_x, p), dot(e.ligne_y, p), dot(e.ligne_z, p));
    monde = monde + balancement(origine, e.position.y);
    s.monde = vec4<f32>(monde, 1.0);
    s.position = position_world_to_clip(monde);
    var n = vec3<f32>(0.0, 1.0, 0.0);
    @if(VERTEX_NORMALS) {
        n = e.normale;
    }
    // Échelle uniforme (plantes) : la matrice 3 × 3 suffit pour la normale.
    s.normale = normalize(vec3<f32>(dot(e.ligne_x.xyz, n), dot(e.ligne_y.xyz, n), dot(e.ligne_z.xyz, n)));
    s.uv = vec2<f32>(0.0);
    @if(VERTEX_UVS_A) {
        s.uv = e.uv;
    }
    s.couleur = vec4<f32>(1.0);
    @if(VERTEX_COLORS) {
        s.couleur = e.couleur;
    }
    return s;
}

@if(!IMPOSTEUR)
@fragment
fn fragment(s: Sortie, @builtin(front_facing) face_avant: bool) -> @location(0) vec4<f32> {
    tramer(s.position, s.tramage, materiau.params2.w > 0.0);
    let couleur = materiau.couleur * s.couleur * textureSample(texture_couleur, echantillonneur, s.uv);
    if (materiau.params.x > 0.0 && couleur.a < materiau.params.x) {
        discard;
    }
    let retourner = materiau.params2.z > 0.5;
    return eclairer(s, couleur.rgb, prepare_world_normal(s.normale, retourner, face_avant));
}

// Éclairage commun aux lots et aux imposteurs (StandardMaterial : lumière directe, ombres reçues, transmission
// diffuse, ambiante, brouillard).
fn eclairer(s: Sortie, base: vec3<f32>, normale_monde: vec3<f32>) -> vec4<f32> {
    let retourner = materiau.params2.z > 0.5;

    var pbr = pbr_input_new();
    pbr.material.base_color = vec4<f32>(base, 1.0);
    pbr.material.perceptual_roughness = materiau.params.y;
    pbr.material.metallic = materiau.params.z;
    pbr.material.diffuse_transmission = materiau.params.w;
    pbr.material.reflectance = vec3<f32>(materiau.params2.y);
    pbr.material.flags = STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT;
    if (retourner) {
        pbr.material.flags = pbr.material.flags | STANDARD_MATERIAL_FLAGS_DOUBLE_SIDED_BIT;
    }
    pbr.flags = MESH_FLAGS_SHADOW_RECEIVER_BIT | MESH_FLAGS_TRANSMITTED_SHADOW_RECEIVER_BIT;
    pbr.frag_coord = s.position;
    pbr.world_position = s.monde;
    pbr.world_normal = normale_monde;
    pbr.is_orthographic = view.clip_from_view[3].w == 1.0;
    pbr.N = normalize(pbr.world_normal);
    pbr.V = calculate_view(s.monde, pbr.is_orthographic);

    var sortie = apply_pbr_lighting(pbr);
    sortie = main_pass_post_lighting_processing(pbr, sortie);
    return sortie;
}

// ---- Imposteurs (shader def IMPOSTEUR) ----

@if(IMPOSTEUR)
@vertex
fn vertex(e: Entree) -> Sortie {
    var s: Sortie;
    let origine = vec3<f32>(e.ligne_x.w, e.ligne_y.w, e.ligne_z.w);
    let niveau = niveau_tramage(length(view.lod_view_world_position.xyz - origine), e.bande);
    s.tramage = niveau;
    if (niveau <= -16 || niveau >= 16) {
        s.position = vec4<f32>(0.0, 0.0, -2.0, 1.0);
        return s;
    }
    // Colonnes de la matrice 3 × 3 (rotation × échelle uniforme).
    let c0 = vec3<f32>(e.ligne_x.x, e.ligne_y.x, e.ligne_z.x);
    let c1 = vec3<f32>(e.ligne_x.y, e.ligne_y.y, e.ligne_z.y);
    let c2 = vec3<f32>(e.ligne_x.z, e.ligne_y.z, e.ligne_z.z);
    let echelle = max(length(c0), 1e-4);
    let centre = origine + c0 * materiau.imposteur.y + c1 * materiau.imposteur.z + c2 * materiau.imposteur.w;
    // Carré vertical tourné vers la caméra.
    let vers = view.world_position.xyz - centre;
    var h = vec3<f32>(vers.x, 0.0, vers.z);
    if (dot(h, h) < 1e-6) {
        h = vec3<f32>(0.0, 0.0, 1.0);
    }
    h = normalize(h);
    let droite = vec3<f32>(h.z, 0.0, -h.x);
    let cote = materiau.imposteur.x * echelle;
    let monde = centre + droite * (e.position.x * cote) + vec3<f32>(0.0, e.position.y * cote, 0.0);
    s.monde = vec4<f32>(monde, 1.0);
    s.position = position_world_to_clip(monde);
    // Direction de la caméra dans le repère du modèle (Mᵀ h) : angle autour de Y. La tuile k est vue depuis
    // (sin θk, 0, cos θk), θk = k × 2π / 8 (même convention que la cuisson, `imposteurs.rs`).
    let d = vec3<f32>(dot(c0, h), dot(c1, h), dot(c2, h));
    var f = atan2(d.x, d.z) / (TAU / TUILES);
    f = f - floor(f / TUILES) * TUILES;
    let i0 = min(floor(f), TUILES - 1.0);
    let i1 = select(i0 + 1.0, 0.0, i0 + 1.0 >= TUILES);
    s.tuiles = vec3<f32>(i0, i1, clamp(f - i0, 0.0, 1.0));
    s.rot_x = c0 / echelle;
    s.rot_y = c1 / echelle;
    s.rot_z = c2 / echelle;
    s.normale = h;
    s.uv = vec2<f32>(e.position.x + 0.5, 0.5 - e.position.y);
    s.couleur = vec4<f32>(1.0);
    return s;
}

// Coordonnée dans l'atlas de la tuile `k` (marge d'un texel et demi : le filtre ne lit pas la tuile voisine).
fn dans_tuile(uv: vec2<f32>, k: f32, texels: vec2<f32>) -> vec2<f32> {
    let marge = 1.5 * TUILES / texels.x;
    let mv = 1.5 / texels.y;
    return vec2<f32>((k + clamp(uv.x, marge, 1.0 - marge)) / TUILES, clamp(uv.y, mv, 1.0 - mv));
}

// Lectures filtrées 2 × 2 (atlas sans mipmaps vu de loin : moins de scintillement).
fn lire_couleur(uv: vec2<f32>, d: vec2<f32>) -> vec4<f32> {
    return 0.25 * (textureSample(texture_couleur, echantillonneur, uv + vec2<f32>(-d.x, -d.y))
        + textureSample(texture_couleur, echantillonneur, uv + vec2<f32>(d.x, -d.y))
        + textureSample(texture_couleur, echantillonneur, uv + vec2<f32>(-d.x, d.y))
        + textureSample(texture_couleur, echantillonneur, uv + vec2<f32>(d.x, d.y)));
}

fn lire_normale(uv: vec2<f32>, d: vec2<f32>) -> vec4<f32> {
    return 0.25 * (textureSample(texture_normales, echantillonneur, uv + vec2<f32>(-d.x, -d.y))
        + textureSample(texture_normales, echantillonneur, uv + vec2<f32>(d.x, -d.y))
        + textureSample(texture_normales, echantillonneur, uv + vec2<f32>(-d.x, d.y))
        + textureSample(texture_normales, echantillonneur, uv + vec2<f32>(d.x, d.y)));
}

@if(IMPOSTEUR)
@fragment
fn fragment(s: Sortie) -> @location(0) vec4<f32> {
    tramer(s.position, s.tramage, true);
    let texels = vec2<f32>(textureDimensions(texture_couleur));
    let d = 0.5 / texels;
    let uv_a = dans_tuile(s.uv, s.tuiles.x, texels);
    let uv_b = dans_tuile(s.uv, s.tuiles.y, texels);
    let a = lire_couleur(uv_a, d);
    let b = lire_couleur(uv_b, d);
    let na = lire_normale(uv_a, d);
    let nb = lire_normale(uv_b, d);
    let t = s.tuiles.z;
    let wa = a.a * (1.0 - t);
    let wb = b.a * t;
    let alpha = wa + wb;
    if (alpha < 0.5) {
        discard;
    }
    // Couleur et normale pondérées par la couverture (un texel vide ne noircit pas le bord).
    let base = materiau.couleur.rgb * (a.rgb * wa + b.rgb * wb) / max(alpha, 1e-4);
    let n_modele = (na.xyz * wa + nb.xyz * wb) / max(alpha, 1e-4) * 2.0 - 1.0;
    var n = s.rot_x * n_modele.x + s.rot_y * n_modele.y + s.rot_z * n_modele.z;
    if (dot(n, n) < 1e-6) {
        n = s.normale;
    }
    return eclairer(s, base, normalize(n));
}

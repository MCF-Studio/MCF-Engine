// Lots instanciés de la végétation lointaine (N3-2, `instances.rs`) : un appel de dessin par (chunk, maillage,
// matériau). Chaque instance porte sa pose (3 lignes d'une matrice affine, repère monde) et sa bande de distance
// (mêmes valeurs qu'une `VisibilityRange` : x..y = fondu d'entrée, z..w = fondu de sortie). Le tramage du fondu
// suit celui de Bevy (`mesh_functions::get_visibility_range_dither_level`, `pbr_functions::visibility_range_dither`) :
// le niveau proche (entités de Bevy) et le lot se croisent sans trou.
// Éclairage : celui du StandardMaterial (`apply_pbr_lighting`, brouillard), sans carte de normales ni effets météo.

import bevy_pbr::render::{
    mesh_view_bindings::view,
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
    // (0 : feuillage à normales sphériques, même règle que `StandardMaterial` sans `double_sided`).
    params2: vec4<f32>,
};

@group(3) @binding(0) var<uniform> materiau: Materiau;
@group(3) @binding(1) var texture_couleur: texture_2d<f32>;
@group(3) @binding(2) var echantillonneur: sampler;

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

fn tramer(frag_coord: vec4<f32>, niveau: i32) {
    if (niveau == 0) {
        return;
    }
    if (niveau <= -16 || niveau >= 16) {
        discard;
    }
    let coords = vec2<u32>(floor(frag_coord.xy)) % 4u;
    let seuil = i32((SEUILS_TRAMAGE[coords.y] >> (coords.x * 8u)) & 0xffu);
    if ((niveau >= 0 && niveau + seuil >= 16) || (niveau < 0 && 1 + niveau + seuil <= 0)) {
        discard;
    }
}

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
    let monde = vec3<f32>(dot(e.ligne_x, p), dot(e.ligne_y, p), dot(e.ligne_z, p));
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

@fragment
fn fragment(s: Sortie, @builtin(front_facing) face_avant: bool) -> @location(0) vec4<f32> {
    tramer(s.position, s.tramage);
    let couleur = materiau.couleur * s.couleur * textureSample(texture_couleur, echantillonneur, s.uv);
    if (materiau.params.x > 0.0 && couleur.a < materiau.params.x) {
        discard;
    }
    let retourner = materiau.params2.z > 0.5;

    var pbr = pbr_input_new();
    pbr.material.base_color = vec4<f32>(couleur.rgb, 1.0);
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
    pbr.world_normal = prepare_world_normal(s.normale, retourner, face_avant);
    pbr.is_orthographic = view.clip_from_view[3].w == 1.0;
    pbr.N = normalize(pbr.world_normal);
    pbr.V = calculate_view(s.monde, pbr.is_orthographic);

    var sortie = apply_pbr_lighting(pbr);
    sortie = main_pass_post_lighting_processing(pbr, sortie);
    return sortie;
}

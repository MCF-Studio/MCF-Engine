// Voile en tissu : le maillage au repos est déformé dans le vertex shader.
//  - gonflement : creux en forme de coussin (nul sur les bords tenus par vergue, ralingues et écoutes), vers le côté
//    sous le vent ; ondulation légère de la toile pleine ;
//  - faseyement : la toile bat (onde qui court du guindant vers la chute) quand le vent la prend mal ;
//  - ris : au-dessous de la voilure établie, la toile remonte vers la vergue.
// Les normales suivent la déformation (différences finies), l'éclairage est celui du StandardMaterial.

import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::globals,
};

struct ExtensionVoile {
    min: vec4<f32>,
    max: vec4<f32>,
    gonflement: f32,
    faseyement: f32,
    cote: f32,
    voilure: f32,
    axe: f32,       // axe de la normale dans le repère du maillage : 0 = x, 2 = z
    creux: f32,     // creux maximal (m)
    phase: f32,
    _r: f32,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> voile: ExtensionVoile;

const PI: f32 = 3.14159265;

// Déplacement le long de la normale pour la position (u en travers, h en hauteur, 0 à 1).
fn deplacement(u: f32, h: f32, t: f32) -> f32 {
    let su = sin(PI * clamp(u, 0.0, 1.0));
    // Tenue en haut (vergue), plus libre en bas.
    let sh = sin(PI * clamp(0.08 + 0.84 * (1.0 - h) * 0.85 + 0.1, 0.0, 1.0));
    let coussin = su * sh;
    let plein = voile.creux * voile.gonflement * coussin;
    let ondulation = 0.03 * voile.gonflement * coussin * sin(h * 21.0 + u * 7.0 - t * 5.0);
    let bat = voile.faseyement * voile.creux * 0.35 * su * sin(u * 17.0 - t * 15.0 + h * 4.0)
        * (0.6 + 0.4 * sin(t * 3.1 + h * 9.0));
    return plein + ondulation + bat;
}

@vertex
fn vertex(entree: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(entree, entree.instance_index);
    let etendue = max(voile.max.xyz - voile.min.xyz, vec3<f32>(1e-3));
    var p = v.position;
    let t = globals.time + voile.phase;

    // Ris : la toile remonte vers le haut de la voile.
    let haut = voile.max.y;
    p.y = haut - (haut - p.y) * max(voile.voilure, 0.06);

    let n_axe = select(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 0.0), voile.axe < 1.0);
    let t_axe = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), voile.axe < 1.0);
    let rel = (v.position - voile.min.xyz) / etendue;
    let u = select(rel.x, rel.z, voile.axe < 1.0);
    let h = rel.y;
    let d = deplacement(u, h, t);
    p += n_axe * d * voile.cote;

    // Normale : pente de la déformation en travers et en hauteur.
    let e = 0.02;
    let largeur = select(etendue.x, etendue.z, voile.axe < 1.0);
    let du = (deplacement(u + e, h, t) - d) / (e * largeur);
    let dh = (deplacement(u, h + e, t) - d) / (e * etendue.y);
    var n = v.normal;
    let s = sign(dot(n, n_axe)) * voile.cote;
    n = normalize(n - (t_axe * du + vec3<f32>(0.0, 1.0, 0.0) * dh) * s);

    let monde = mesh_functions::get_world_from_local(entree.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(monde, vec4<f32>(p, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(n, entree.instance_index);
@if(VERTEX_UVS_A)
    out.uv = v.uv;
@if(VERTEX_UVS_B)
    out.uv_b = v.uv_b;
@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(monde, v.tangent, entree.instance_index);
@if(VERTEX_COLORS)
    out.color = v.color;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = entree.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(entree.instance_index, monde[3]);
    return out;
}

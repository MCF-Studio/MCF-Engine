// Air chaud (mcf_ambiance::particules::chaleur) : quad face caméra, tourné autour de l'axe haut de la source,
// qui relit l'image opaque déjà rendue (texture de transmission d'écran) avec un décalage animé qui monte.
// Sommets : position = coin du quad unité (±0,5), uv = coin (−1..1). Taille : échelle du Transform.
// Intensité : MeshTag de l'entité (0 à 1 000).

// La texture de transmission n'existe que si la caméra a `ScreenSpaceTransmission` : sans elle, rien n'est dessiné.
import bevy_pbr::render::mesh_view_bindings as vb;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
import bevy_pbr::render::mesh_functions::{get_world_from_local, get_tag};

struct Sommet {
    @builtin(instance_index) instance: u32,
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

struct VersFragment {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) intensite: f32,
    // Pixels par mètre à la profondeur de la source (le décalage est donné en mètres d'air).
    @location(2) @interpolate(flat) px_par_m: f32,
};

// Position dans le repère de la vue d'un point donné RELATIVEMENT à la caméra (m).
//
// Jamais `view.clip_from_world * position monde` ici (C-2026-12-16-R4). Loin de l'origine du monde (carte du jeu : 8 à
// 16 km), une position monde en `f32` n'a plus que 1 mm de précision, et les termes de `clip_from_world` valent des
// dizaines de milliers : le point projeté saute de 0,5 px en moyenne à 3 m (1,4 px à 1 m) à chaque image quand la
// caméra tourne (simulation `f32`). La différence « point − caméra » de deux `f32` voisins est exacte : on projette
// donc cette différence, tournée par la rotation de la vue seule.
fn vue_depuis_relatif(relatif: vec3<f32>) -> vec3<f32> {
    let rotation = mat3x3<f32>(
        view.view_from_world[0].xyz,
        view.view_from_world[1].xyz,
        view.view_from_world[2].xyz,
    );
    return rotation * relatif;
}

@vertex
fn vertex(s: Sommet) -> VersFragment {
    var o: VersFragment;
    let m = get_world_from_local(s.instance);
    let centre = m[3].xyz;
    let largeur = length(m[0].xyz);
    let hauteur = length(m[1].xyz);
    let haut = m[1].xyz / max(hauteur, 1e-4);
    // Face à la caméra, autour de l'axe haut de la source.
    let vers = view.world_position - centre;
    let d = cross(haut, vers);
    let droite = select(m[0].xyz / max(largeur, 1e-4), normalize(d), dot(d, d) > 1e-8);
    // `vers` = caméra − centre : le coin relatif à la caméra part de `-vers` (différence exacte de deux `f32` voisins).
    let relatif = droite * (s.position.x * largeur) + haut * (s.position.y * hauteur) - vers;
    o.clip = view.clip_from_view * vec4<f32>(vue_depuis_relatif(relatif), 1.0);
    o.uv = s.uv;
    o.intensite = f32(get_tag(s.instance)) / 1000.0;
    let centre_clip = view.clip_from_view * vec4<f32>(vue_depuis_relatif(-vers), 1.0);
    o.px_par_m = view.clip_from_view[1][1] * 0.5 * view.viewport.w / max(centre_clip.w, 0.1);
    return o;
}

fn hachage2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn bruit(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let w = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hachage2(i), hachage2(i + vec2<f32>(1.0, 0.0)), w.x),
        mix(hachage2(i + vec2<f32>(0.0, 1.0)), hachage2(i + vec2<f32>(1.0, 1.0)), w.x),
        w.y,
    );
}

@fragment
fn fragment(i: VersFragment) -> @location(0) vec4<f32> {
    let uv = clamp(i.uv, vec2<f32>(-1.0), vec2<f32>(1.0));
    // Colonne d'air : nulle sur les bords, naît au pied (sur le capot), s'éteint en montant.
    let masque = (1.0 - smoothstep(0.55, 1.0, abs(uv.x)))
        * smoothstep(-1.0, -0.7, uv.y)
        * (1.0 - smoothstep(-0.1, 1.0, uv.y));
    if (masque * i.intensite <= 0.001) {
        discard;
    }
    // Bruit qui monte (≈ 0,6 m/s) et ondule : deux octaves, deux composantes.
    let t = globals.time;
    let p = vec2<f32>(uv.x * 2.5, uv.y * 2.0 - t * 2.2);
    let n = vec2<f32>(bruit(p * 3.0) - 0.5, bruit(p * 3.0 + vec2<f32>(17.3, 4.1)) - 0.5)
        + 0.5 * vec2<f32>(bruit(p * 7.0 + 5.0) - 0.5, bruit(p * 7.0 + vec2<f32>(2.7, 9.3)) - 0.5);
    // Décalage apparent : au plus 1 cm d'air, converti en pixels, borné à 12 px.
    let ecart_px = clamp(n * 2.0 * 0.01 * i.intensite * masque * i.px_par_m, vec2<f32>(-12.0), vec2<f32>(12.0));
    // Fondu sur les bords : sans décalage, l'image relue est l'image d'origine (aucune couture).
    let a = masque * saturate(i.intensite * 3.0);
    var sortie = vec4<f32>(0.0);
    @if(VIEW_TRANSMISSION_TEXTURE) {
        // `clip.xy` : pixels de la cible entière (viewport compris), comme la texture de transmission.
        let taille = vec2<f32>(textureDimensions(vb::view_transmission_texture));
        let fond = textureSampleLevel(
            vb::view_transmission_texture,
            vb::view_transmission_sampler,
            (i.clip.xy + ecart_px) / taille,
            0.0,
        );
        sortie = vec4<f32>(fond.rgb * a, a);
    }
    if (sortie.a <= 0.0) {
        discard;
    }
    return sortie;
}

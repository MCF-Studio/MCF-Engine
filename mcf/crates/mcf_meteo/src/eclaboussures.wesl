// Éclaboussures des gouttes de pluie : une petite couronne et quelques gouttelettes à chaque point d'impact
// calculé par `eclaboussures_calcul.wesl`. Maillage : un quad par éclaboussure, position = (coin.x, coin.y, indice).
// Éclairées par le ciel et le soleil (uniforme) et par les lumières locales de la grappe du fragment
// (lampadaires, phares), même calcul que la pluie (`precipitations.wesl`).

import bevy_pbr::render::mesh_view_bindings::{view, clustered_lights};
import bevy_pbr::render::clustered_forward::{
    view_fragment_cluster_index, unpack_clusterable_object_index_ranges, get_clusterable_object_id,
};

struct Uniformes {
    couleur: vec3<f32>,   // éclairage des gouttes (linéaire, cd/m²)
    luminosite: f32,
    taille: f32,          // demi-largeur de la couronne à pleine ouverture (m)
    demi_largeur: f32,    // demi-côté de la zone autour de la caméra (m)
    actives: f32,         // nombre d'éclaboussures vivantes
    albedo_locales: f32,  // albédo pour les lumières locales (lampadaires, phares) ; 0 = pas lues
};
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: Uniformes;
// xyz = point d'impact, w = âge normalisé (négatif : pas d'impact).
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var impacts: texture_2d<f32>;

const PI: f32 = 3.14159265359;

fn hachage(x_in: u32) -> u32 {
    var x = x_in;
    x ^= x >> 16u; x *= 0x7feb352du;
    x ^= x >> 15u; x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}
fn hachage_f(x: u32) -> f32 { return f32(hachage(x) & 0x00FFFFFFu) / 16777216.0; }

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

struct Sommet {
    @location(0) position: vec3<f32>,
};

struct VersFragment {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) age: f32,
    @location(2) @interpolate(flat) alpha: f32,
    @location(3) @interpolate(flat) graine: u32,
    @location(4) @interpolate(flat) elevation: f32,
    // Position monde et profondeur de vue (négative devant la caméra) du fragment : lumières locales.
    @location(5) monde: vec3<f32>,
    @location(6) profondeur: f32,
};

@vertex
fn vertex(s: Sommet) -> VersFragment {
    var o: VersFragment;
    let i = u32(s.position.z);
    let cote = u32(textureDimensions(impacts).x);
    let e = textureLoad(impacts, vec2<u32>(i % cote, i / cote), 0);
    o.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
    o.uv = s.position.xy;
    o.age = e.w;
    o.alpha = 0.0;
    o.graine = hachage(i ^ 0xB5297A4Du);
    o.elevation = 0.0;
    o.monde = vec3<f32>(0.0);
    o.profondeur = 0.0;
    if (e.w < 0.0 || f32(i) >= u.actives) {
        // Sommet dégénéré : le triangle est éliminé.
        return o;
    }
    let vers = view.world_position - e.xyz;
    let distance = length(vers);
    let vers_camera = vers / max(distance, 1e-4);
    var droite = cross(vec3<f32>(0.0, 1.0, 0.0), vers_camera);
    droite = select(vec3<f32>(1.0, 0.0, 0.0), normalize(droite), dot(droite, droite) > 1e-6);
    let haut = cross(vers_camera, droite);
    let l = u.taille * (0.7 + 0.6 * hachage_f(o.graine));
    // Légèrement vers la caméra, pour ne pas se battre avec la surface touchée.
    // Le quad descend de 0,2 sous le point d'impact : la moitié avant du rond à la surface y tient.
    // `vers` = caméra − impact : le coin relatif à la caméra part de `-vers` (différence exacte de deux `f32` voisins).
    let relatif = (droite * s.position.x + haut * (s.position.y * 1.2 - 0.2)) * l + vers_camera * 0.02 - vers;
    o.elevation = abs(vers_camera.y);
    let vue = vue_depuis_relatif(relatif);
    o.clip = view.clip_from_view * vec4<f32>(vue, 1.0);
    // Lumières locales : position monde (précision du millimètre suffisante pour l'éclairage) et profondeur de vue
    // tirée du relatif (exacte).
    o.monde = view.world_position + relatif;
    o.profondeur = vue.z;
    o.alpha = saturate(1.0 - distance / u.demi_largeur) * saturate(distance / 0.3) * u.luminosite;
    return o;
}

// Copie de `POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE` (bevy_pbr/src/render/mesh_view_types.wesl, Bevy 0.20) : ce
// module n'est pas importable depuis un shader hors de bevy_pbr (même choix que `precipitations.wesl`).
const SPOT_Y_NEGATIF: u32 = 1u << 1u;

// Henyey-Greenstein, normalisée à 1 en moyenne sur la sphère.
fn phase(cos_t: f32, g: f32) -> f32 {
    let d = 1.0 + g * g - 2.0 * g * cos_t;
    return (1.0 - g * g) / (d * sqrt(d));
}

// Lumières ponctuelles et spots de la grappe du fragment (sans ombre) : luminance d'une eau d'albédo 1 (cd/m²).
// Même calcul et même phase que les gouttes de `precipitations.wesl` (g = 0,6 : l'eau renvoie surtout vers
// l'avant, donc une éclaboussure en contre-jour d'un lampadaire brille plus que vue du côté de la lumière).
fn lumieres_locales(p: vec3<f32>, frag: vec2<f32>, profondeur: f32) -> vec3<f32> {
    let grappe = view_fragment_cluster_index(frag, profondeur, false);
    let plages = unpack_clusterable_object_index_ranges(grappe);
    let vers_camera = normalize(view.world_position - p);
    let g = 0.6;
    let part = 0.7;
    var somme = vec3<f32>(0.0);
    for (var i = plages.first_point_light_index_offset; i < plages.first_rect_light_index_offset; i = i + 1u) {
        let id = get_clusterable_object_id(i);
        let l = &clustered_lights.data[id];
        let vers_lumiere = (*l).position_radius.xyz - p;
        let d2 = max(dot(vers_lumiere, vers_lumiere), 0.0001);
        let f = d2 * (*l).color_inverse_square_range.w;
        let portee = saturate(1.0 - f * f);
        let dir = vers_lumiere * inverseSqrt(d2);
        var e = (*l).color_inverse_square_range.rgb * (portee * portee / d2);
        if (i >= plages.first_spot_light_index_offset) {
            var axe = vec3<f32>((*l).light_custom_data.x, 0.0, (*l).light_custom_data.y);
            axe.y = sqrt(max(0.0, 1.0 - axe.x * axe.x - axe.z * axe.z));
            if (((*l).flags & SPOT_Y_NEGATIF) != 0u) {
                axe.y = -axe.y;
            }
            let a = saturate(dot(-axe, dir) * (*l).light_custom_data.z + (*l).light_custom_data.w);
            e = e * (a * a);
        }
        // Angle entre la propagation (lumière → eau) et la vue (eau → caméra).
        somme = somme + e * ((1.0 - part) + part * phase(dot(-dir, vers_camera), g));
    }
    return somme * (1.0 / PI);
}

@fragment
fn fragment(i: VersFragment) -> @location(0) vec4<f32> {
    let t = i.age;
    let x = i.uv.x;                 // −1 → 1
    let h = i.uv.y * 1.2 - 0.2;     // hauteur au-dessus de la surface (le quad descend un peu dessous)
    let graine = hachage_f(i.graine) * 6.2831853;

    // Rond à la surface : une ellipse qui s'élargit, d'autant plus aplatie qu'on la regarde de côté.
    let aplati = max(i.elevation, 0.12);
    let rayon = 0.15 + 0.75 * t;
    let d = length(vec2<f32>(x, h / aplati));
    let ecart = (d - rayon) / 0.07;
    let rond = exp(-ecart * ecart) * (1.0 - t);

    // Couronne : un voile d'eau qui s'évase, monte vite puis retombe (60 % de la vie). Vue de côté, ses bords
    // sont plus lumineux que sa face, et son sommet est dentelé.
    let tc = saturate(t / 0.6);
    let rc = 0.1 + 0.3 * tc;
    let hc = 0.6 * sin(PI * min(tc * 1.15, 1.0));
    var couronne = 0.0;
    if (hc > 0.01 && h > 0.0) {
        let r_y = rc * (0.7 + 0.5 * saturate(h / hc));
        let cote = abs(x) / r_y;
        let angle = asin(clamp(x / r_y, -1.0, 1.0));
        let sommet = hc * (0.72 + 0.28 * cos(angle * 5.0 + graine));
        let dedans = (1.0 - smoothstep(0.85, 1.0, cote)) * (1.0 - smoothstep(sommet * 0.75, sommet, h));
        couronne = dedans * (0.22 + 0.78 * cote * cote * cote * cote) * (1.0 - tc);
    }

    // Gouttelettes projetées depuis le bord de la couronne (trajectoires balistiques).
    var gouttes = 0.0;
    for (var k = 0u; k < 6u; k++) {
        let hk = hachage(i.graine + k * 0x9E3779B9u);
        let vx = (hachage_f(hk) * 2.0 - 1.0) * 1.2;
        let vy = 1.9 + 1.4 * hachage_f(hk ^ 0x85EBCA6Bu);
        let centre = vec2<f32>(vx * (0.1 + t), vy * t - 3.0 * t * t);
        let e = vec2<f32>(x, h) - centre;
        gouttes += exp(-dot(e, e) / 0.0016) * step(0.0, centre.y);
    }

    let eau = saturate(rond * 0.55 + couronne * 0.8 + gouttes * (1.0 - t * t));
    // Alpha prémultiplié : l'eau ajoute sa lumière et ne cache qu'un peu ce qui est derrière (jamais de point
    // sombre devant une surface plus lumineuse qu'elle).
    let a = eau * i.alpha;
    // Rien à ajouter : la boucle des lumières est évitée hors de l'eau (la plus grande partie du quad).
    if (a <= 0.001) {
        discard;
    }
    var recu = u.couleur;
    if (u.albedo_locales > 0.0) {
        recu = recu + u.albedo_locales * lumieres_locales(i.monde, i.clip.xy, i.profondeur);
    }
    let lumiere = recu * view.exposure * 1.3;
    return vec4<f32>(lumiere * a, a * 0.3);
}

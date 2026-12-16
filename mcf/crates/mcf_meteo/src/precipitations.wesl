// Pluie et neige, portées de `rain_draw.hlsl` de SkyForge.
//
// Particules sans état : la position de chaque goutte est une fonction de son indice, du temps et du déplacement
// cumulé par le vent. Les gouttes vivent dans une boîte toroïdale centrée sur la caméra (elles « bouclent » au lieu
// de réapparaître). Les vitesses de chute et le flottement des flocons sont quantifiés pour que tout boucle
// exactement sur `periode` secondes : aucun saut visible, aucune perte de précision sur des heures de jeu.
//
// Maillage : un quad par particule. Attribut position = (coin.x, coin.y, indice de la particule).

import bevy_pbr::render::mesh_view_bindings::{view, clustered_lights};
import bevy_pbr::render::clustered_forward::{
    view_fragment_cluster_index, unpack_clusterable_object_index_ranges, get_clusterable_object_id,
};

struct Uniformes {
    decalage_vent: vec3<f32>,   // déplacement cumulé par le vent (m), bouclé sur la boîte
    temps: f32,                 // temps bouclé sur `periode` (s)
    boite: vec3<f32>,           // dimensions de la boîte (m)
    actives: f32,               // nombre de particules affichées
    vent: vec3<f32>,            // vent local (m/s), pour l'inclinaison des traînées
    facteur_neige: f32,         // part des particules qui sont des flocons
    couleur: vec3<f32>,         // éclairage des gouttes (linéaire)
    trainee: f32,               // durée d'exposition simulée (s) : longueur des traînées
    luminosite: f32,
    quantum_vitesse: f32,       // pas des vitesses de chute : hauteur de boîte / période (m/s)
    periode: f32,               // période de bouclage (s)
    albedo_locales: f32,        // albédo pour les lumières locales (lampadaires, phares) ; 0 = pas lues
    abris: vec4<f32>,           // carte des abris : inutilisé (0), inutilisé (0), côté d'une case, cases par côté
};
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: Uniformes;
// Hauteur du plus haut toit au-dessus de chaque case (R32Float).
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var carte_abris: texture_2d<f32>;

// Vrai si le point est sous un abri (toit, pont, véhicule).
fn sous_abri(p: vec3<f32>) -> bool {
    let n = i32(u.abris.w);
    if (n <= 0) {
        return false;
    }
    // Origine (x, z) de la grille : 2 premières cases de la ligne n de la texture, pas un uniforme. Le matériau ne
    // change donc pas quand la caméra bouge (C-2026-12-15-E3, voir `GrilleAbris::image`).
    let o = vec2<f32>(textureLoad(carte_abris, vec2<i32>(0, n), 0).r, textureLoad(carte_abris, vec2<i32>(1, n), 0).r);
    let c = vec2<i32>(floor((p.xz - o) / u.abris.z));
    if (any(c < vec2<i32>(0)) || any(c >= vec2<i32>(n))) {
        return false;
    }
    return p.y < textureLoad(carte_abris, c, 0).r;
}

const PI: f32 = 3.14159265359;

fn hachage(x_in: u32) -> u32 {
    var x = x_in;
    x ^= x >> 16u; x *= 0x7feb352du;
    x ^= x >> 15u; x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}
fn hachage_f(x: u32) -> f32 { return f32(hachage(x) & 0x00FFFFFFu) / 16777216.0; }

struct Particule {
    position: vec3<f32>,   // monde : abris et lumières locales seulement
    // Position relative à la caméra (m) : géométrie du quad et projection (voir `vue_depuis_relatif`).
    relatif: vec3<f32>,
    vitesse: vec3<f32>,
    neige: bool,
    alpha: f32,
};

fn particule(i: u32) -> Particule {
    var p: Particule;
    let h = hachage(i * 0x9E3779B9u + 0x632BE5ABu);
    let r = vec3<f32>(hachage_f(h), hachage_f(h ^ 0x85EBCA6Bu), hachage_f(h ^ 0xC2B2AE35u));
    p.neige = hachage_f(h ^ 0x27D4EB2Fu) < u.facteur_neige;

    // Vitesse de chute, arrondie à un multiple de `quantum_vitesse` : en `periode` secondes, chaque particule
    // parcourt un nombre entier de hauteurs de boîte.
    let variation = 0.85 + 0.3 * hachage_f(h ^ 0x165667B1u);
    let chute_visee = select(9.0, 1.1, p.neige) * variation;
    let chute = max(round(chute_visee / u.quantum_vitesse), 1.0) * u.quantum_vitesse;

    var rel = r * u.boite + u.decalage_vent - vec3<f32>(0.0, chute * u.temps, 0.0);
    p.vitesse = vec3<f32>(u.vent.x, -chute, u.vent.z);

    if (p.neige) {
        // Flottement : fréquence entière sur la période, donc périodique lui aussi.
        let tours = round(u.periode * (1.5 + hachage_f(h ^ 0xD3A2646Cu)) / (2.0 * PI));
        let w = 2.0 * PI * tours / u.periode;
        let phase = w * u.temps + hachage_f(h ^ 0xFD7046C5u) * 2.0 * PI;
        let amplitude = 0.6 / max(w, 0.1);
        rel += vec3<f32>(sin(phase), 0.0, cos(phase * 1.0)) * amplitude;
        p.vitesse += vec3<f32>(cos(phase), 0.0, -sin(phase)) * 0.6;
    }

    // Boîte toroïdale centrée sur la caméra.
    let camera = view.world_position;
    p.relatif = (fract((rel - camera) / u.boite + 0.5) - 0.5) * u.boite;
    p.position = camera + p.relatif;

    let distance = length(p.relatif);
    let demi = 0.5 * min(u.boite.x, u.boite.z);
    // Tout près de la caméra, une goutte floue remplirait l'écran d'une barre : elle s'efface entre 2,5 et 0,6 m
    // (un flocon, lent et petit, peut passer plus près).
    let proche = select(saturate((distance - 0.6) / 1.9), saturate(distance / 0.5), p.neige);
    p.alpha = saturate(1.0 - distance / demi) * proche * u.luminosite;
    if (f32(i) >= u.actives || sous_abri(p.position)) {
        p.alpha = 0.0;
    }
    return p;
}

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
    @location(1) alpha: f32,
    @location(2) @interpolate(flat) neige: f32,
    // Position monde et profondeur de vue (négative devant la caméra) du fragment : lumières locales.
    @location(3) monde: vec3<f32>,
    @location(4) profondeur: f32,
};

@vertex
fn vertex(s: Sommet) -> VersFragment {
    var o: VersFragment;
    let coin = s.position.xy;          // x dans {-1, 1}, y dans {0, 1}
    let p = particule(u32(s.position.z));
    let vers_camera = normalize(-p.relatif);

    // Coin du quad, relatif à la caméra. Près de la caméra, la demi-largeur d'une goutte vaut 2,5 à 4,5 mm : ajoutée à
    // une position monde, chaque bord s'arrondissait au pas de 1 mm du `f32` à 14 km (largeur fausse de 1 mm au pire,
    // soit 10 à 20 %, différente à chaque image).
    var relatif: vec3<f32>;
    var couverture = 1.0;
    if (p.neige) {
        // Flocon : petit carré face caméra (rond dans le fragment), légère traînée.
        let h = hachage(u32(s.position.z) ^ 0xB5297A4Du);
        let taille = mix(0.008, 0.02, hachage_f(h));
        let droite = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), vers_camera));
        let haut = cross(vers_camera, droite);
        let q = vec2<f32>(coin.x, coin.y * 2.0 - 1.0);
        relatif = p.relatif + (droite * q.x + haut * q.y) * taille - p.vitesse * u.trainee * 0.15 * coin.y;
    } else {
        // Goutte : étirée selon la vitesse (flou de mouvement simulé), tournée vers la caméra. Diamètre réel de
        // 2,5 à 4,5 mm ; au loin, elle garde au moins ~1,5 pixel de large et s'éclaircit d'autant (sinon le
        // trait, plus fin qu'un pixel, se hache en pointillés).
        let h = hachage(u32(s.position.z) ^ 0xB5297A4Du);
        let rayon = mix(0.00125, 0.00225, hachage_f(h));
        let distance = length(p.relatif);
        let pixel = 2.0 * distance / (view.clip_from_view[1][1] * view.viewport.w);
        let demi = max(rayon * 2.0, pixel * 0.75);
        couverture = rayon * 2.0 / demi;
        let axe = p.vitesse * u.trainee;
        let cote = normalize(cross(normalize(axe + 1e-5), vers_camera)) * demi;
        relatif = p.relatif + cote * coin.x - axe * coin.y;
    }

    let vue = vue_depuis_relatif(relatif);
    o.clip = view.clip_from_view * vec4<f32>(vue, 1.0);
    if (p.alpha <= 0.0) {
        // Sommet dégénéré : le triangle est éliminé.
        o.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
    }
    o.uv = coin;
    o.alpha = p.alpha * couverture;
    o.neige = select(0.0, 1.0, p.neige);
    o.monde = view.world_position + relatif;
    o.profondeur = vue.z;
    return o;
}

// Copie de `POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE` (bevy_pbr/src/render/mesh_view_types.wesl, Bevy 0.20) : ce
// module n'est pas importable depuis un shader hors de bevy_pbr (même choix que mcf_ambiance/particules.wesl).
const SPOT_Y_NEGATIF: u32 = 1u << 1u;

// Henyey-Greenstein, normalisée à 1 en moyenne sur la sphère.
fn phase(cos_t: f32, g: f32) -> f32 {
    let d = 1.0 + g * g - 2.0 * g * cos_t;
    return (1.0 - g * g) / (d * sqrt(d));
}

// Lumières ponctuelles et spots de la grappe du fragment (sans ombre) : luminance d'une particule d'albédo 1
// (cd/m²). Couleur × intensité de Bevy = candela ; éclairement = I / d² × fin de portée de Bevy (même calcul que
// `getDistanceAttenuation`). Une goutte d'eau renvoie surtout vers l'avant (réfraction) : g = 0,6, d'où une pluie
// très visible en contre-jour d'un lampadaire (≈ 7 fois) et discrète vue du côté de la lumière (≈ 0,4 fois). Un
// flocon diffuse plus également (g = 0,3). Moyenne sur la sphère = 1 : même énergie qu'une surface mate (E / π).
fn lumieres_locales(p: vec3<f32>, frag: vec2<f32>, profondeur: f32, neige: bool) -> vec3<f32> {
    let grappe = view_fragment_cluster_index(frag, profondeur, false);
    let plages = unpack_clusterable_object_index_ranges(grappe);
    let vers_camera = normalize(view.world_position - p);
    let g = select(0.6, 0.3, neige);
    let part = select(0.7, 0.5, neige);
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
        // Angle entre la propagation (lumière → goutte) et la vue (goutte → caméra).
        somme = somme + e * ((1.0 - part) + part * phase(dot(-dir, vers_camera), g));
    }
    return somme * (1.0 / PI);
}

// Lumière reçue : ciel et soleil (uniforme) + lumières locales, si elles sont lues.
fn lumiere_recue(i: VersFragment) -> vec3<f32> {
    var recu = u.couleur;
    if (u.albedo_locales > 0.0) {
        recu = recu + u.albedo_locales * lumieres_locales(i.monde, i.clip.xy, i.profondeur, i.neige > 0.5);
    }
    return recu * view.exposure;
}

@fragment
fn fragment(i: VersFragment) -> @location(0) vec4<f32> {
    if (i.neige > 0.5) {
        let r = length(vec2<f32>(i.uv.x, i.uv.y * 2.0 - 1.0));
        let flocon = 1.0 - smoothstep(0.4, 1.0, r);
        // Alpha prémultiplié : un flocon est opaque, il cache ce qui est derrière lui.
        let a = i.alpha * flocon * 0.9;
        if (a <= 0.001) {
            discard;
        }
        return vec4<f32>(lumiere_recue(i) * 1.6 * a, a);
    }
    // Goutte : bords doux, tête nette en bas (uv.y = 0) et traînée qui s'efface vers le haut. L'eau fait
    // lentille : un filet de lumière plus vif au centre.
    // (uv bornés : avec le MSAA, ils débordent un peu aux bords du quad, et pow d'un négatif donne NaN.)
    let x = clamp(i.uv.x, -1.0, 1.0);
    let y = saturate(i.uv.y);
    let travers = exp(-x * x * 3.5);
    let long = smoothstep(0.0, 0.06, y) * pow(1.0 - y, 1.5);
    let coeur = exp(-x * x * 24.0);
    // Une goutte est transparente : elle ajoute la lumière qu'elle renvoie, sans rien cacher (alpha nul en
    // prémultiplié). Mélangée normalement, elle faisait des points sombres devant un ciel plus lumineux qu'elle.
    let a = i.alpha * travers * long * 0.6;
    // Rien à ajouter : la boucle des lumières est évitée sur les bords et la fin des traînées.
    if (a <= 0.001) {
        discard;
    }
    return vec4<f32>(lumiere_recue(i) * (1.0 + 1.4 * coeur) * a, 0.0);
}

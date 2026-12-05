// Surface de l'océan : maillage radial centré sur la caméra, déplacé par 4 vagues de Gerstner (la houle, au pic du
// spectre) et par 3 cascades FFT (la mer du vent), éclairé par le PBR de Bevy (reflets du ciel / de l'atmosphère,
// soleil, brouillard). Porté de `ocean_draw.hlsl` de SkyForge, avec les vagues de bord (`ShoreWaves.hlsli`) quand
// le jeu fournit le fond (voir `rivage.rs`, dont les fonctions sont la copie exacte côté CPU).
//
// LOD : la plus petite cascade ne déplace plus les sommets au-delà de `lod_proche` (elle reste dans la normale),
// les cascades s'effacent entre 0,7 et 1 × `lod_loin`, et les détails de la normale s'estompent avec la distance
// (anti-crénelage).

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    mesh_view_bindings::{view, lights},
};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::nuages_commun::{hachage33, perlin3, worley3};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct ExtensionOcean {
    vague_a: array<vec4<f32>, 4>,   // direction x, direction z, k (rad/m), ω (rad/s)
    vague_b: array<vec4<f32>, 4>,   // amplitude (m), raideur, phase, -
    niveau: f32,
    temps: f32,
    rayon: f32,          // rayon du maillage (m)
    part_lineaire: f32,  // part linéaire de la répartition des sommets
    quads: f32,          // quads par côté
    ecume: f32,          // intensité de l'écume
    vent: f32,           // vitesse du vent (m/s)
    amplitude_houle: f32, // amplitude crête de la houle de Gerstner (m)
    tailles: vec4<f32>,  // taille du motif de chaque cascade FFT (m), w = 1 si la FFT est active
    lod_proche: f32,
    lod_loin: f32,
    pluie: f32,          // intensité de la pluie [0, 1]
    lueur_ecume: f32,    // luminance minimale de l'écume (cd/m²) : la lumière du ciel diffusée par les bulles
    rivage: vec4<f32>,      // grille du rivage : origine x, origine z, côté (m), 1 si active
    bord: vec4<f32>,        // vagues de bord : amplitude, longueur d'onde, jet de rive, pulsation
    couleur_fond: vec4<f32>,
    amplitude_mer_du_vent: f32, // amplitude crête de la mer du vent (cascades FFT, m)
};
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> ocean: ExtensionOcean;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var deplacement_fft: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var echantillonneur: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var derivees_fft: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var carte_rivage: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var carte_sillages: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var filtre_sillages: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var<uniform> zone_sillages: vec4<f32>;
// Coques étanches (`coques.rs`) : [nombre], puis par coque 3 lignes monde → coque et [x min, y min, x max, y max].
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<storage, read> coques: array<vec4<f32>>;
// Demi-largeurs des profils : NX × NY par coque, par paquets de 4.
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var<storage, read> largeurs_coques: array<vec4<f32>>;

const COQUE_NX: u32 = 48u;
const COQUE_NY: u32 = 24u;
// Retrait vers l'intérieur (m) : l'eau va jusqu'au bordé, sans jamais le dépasser vers l'extérieur.
const COQUE_MARGE: f32 = 0.02;

fn largeur_coque(k: u32, i: u32, j: u32) -> f32 {
    let n = k * COQUE_NX * COQUE_NY + j * COQUE_NX + i;
    return largeurs_coques[n / 4u][n % 4u];
}

// Le point (monde) est-il dans une coque étanche ? Même calcul que `ProfilCoque::contient`.
fn dans_une_coque(p: vec3<f32>) -> bool {
    let nombre = u32(coques[0].x);
    for (var k = 0u; k < nombre; k++) {
        let b = 1u + k * 4u;
        let q = vec4<f32>(p, 1.0);
        let l = vec3<f32>(dot(coques[b], q), dot(coques[b + 1u], q), dot(coques[b + 2u], q));
        let bo = coques[b + 3u];
        if (l.x <= bo.x || l.x >= bo.z || l.y <= bo.y) {
            continue;
        }
        // Au-dessus de la coque : son emprise (ligne du haut), sur toute la hauteur.
        let fx = (l.x - bo.x) / (bo.z - bo.x) * f32(COQUE_NX - 1u);
        let fy = (min(l.y, bo.w) - bo.y) / (bo.w - bo.y) * f32(COQUE_NY - 1u);
        let i = min(u32(fx), COQUE_NX - 2u);
        let j = min(u32(fy), COQUE_NY - 2u);
        let sx = fx - f32(i);
        let sy = fy - f32(j);
        let bas = mix(largeur_coque(k, i, j), largeur_coque(k, i + 1u, j), sx);
        let haut = mix(largeur_coque(k, i, j + 1u), largeur_coque(k, i + 1u, j + 1u), sx);
        if (abs(l.z) < mix(bas, haut, sy) - COQUE_MARGE) {
            return true;
        }
    }
    return false;
}

const TAU: f32 = 6.28318530718;

// ---------------------------------------------------------------------------------------------------------------
// Vagues de bord (copie de `rivage.rs`).

struct Rivage {
    fond: f32,
    distance: f32,          // distance signée au rivage (m), < 0 en mer
    normale: vec2<f32>,     // vers la terre
    trajet: f32,            // temps (s) qu'il reste à une vague de bord pour atteindre le rivage
    fond_amont: f32,        // fond un peu plus au large : borne la hauteur de la vague qui arrive
    poids: f32,             // 0 hors de la grille, fondu sur les bords de la grille
};

fn lire_rivage(xz: vec2<f32>) -> Rivage {
    var r: Rivage;
    r.fond = -1e4;
    r.distance = -1e4;
    r.normale = vec2<f32>(0.0);
    r.trajet = 0.0;
    r.fond_amont = -1e4;
    r.poids = 0.0;
    if (ocean.rivage.w <= 0.0) {
        return r;
    }
    // La carte fait 2n × n texels : moitié gauche (fond, distance, normale), moitié droite (temps de trajet).
    let n = vec2<i32>(i32(textureDimensions(carte_rivage).y));
    let nf = vec2<f32>(n);
    let u = (xz - ocean.rivage.xy) / ocean.rivage.z;
    if (any(u < vec2<f32>(0.0)) || any(u > vec2<f32>(1.0))) {
        return r;
    }
    let q = clamp(u * nf - 0.5, vec2<f32>(0.0), nf - 1.0);
    let i0 = vec2<i32>(floor(q));
    let i1 = min(i0 + 1, n - 1);
    let t = q - floor(q);
    let a = textureLoad(carte_rivage, i0, 0);
    let b = textureLoad(carte_rivage, vec2<i32>(i1.x, i0.y), 0);
    let c = textureLoad(carte_rivage, vec2<i32>(i0.x, i1.y), 0);
    let d = textureLoad(carte_rivage, i1, 0);
    let v = mix(mix(a, b, t.x), mix(c, d, t.x), t.y);
    let droite = vec2<i32>(n.x, 0);
    let va = mix(
        mix(textureLoad(carte_rivage, i0 + droite, 0).xy, textureLoad(carte_rivage, vec2<i32>(i1.x, i0.y) + droite, 0).xy, t.x),
        mix(textureLoad(carte_rivage, vec2<i32>(i0.x, i1.y) + droite, 0).xy, textureLoad(carte_rivage, i1 + droite, 0).xy, t.x),
        t.y,
    );
    r.trajet = va.x;
    r.fond_amont = va.y;
    r.fond = v.x;
    r.distance = v.y;
    r.normale = select(vec2<f32>(0.0), normalize(v.zw), dot(v.zw, v.zw) > 1e-8);
    // Fondu sur les 8 % du bord de la grille : pas de couture quand la grille se déplace.
    let bord = min(min(u.x, 1.0 - u.x), min(u.y, 1.0 - u.y));
    r.poids = smoothstep(0.0, 0.08, bord);
    return r;
}

// Atténuation en eau peu profonde d'une composante d'amplitude crête `amplitude` (copie de `rivage.rs`) : la
// houle de Gerstner et la mer du vent ont chacune la leur.
fn attenuation_houle(profondeur: f32, amplitude: f32) -> f32 {
    let rampe = 0.12 + 0.88 * saturate(profondeur / 6.0);
    let limite = (0.35 * max(profondeur, 0.0) + 0.03) / max(amplitude, 1e-3);
    return saturate(min(rampe, limite));
}

// Phase des vagues de bord. `trajet` : temps (s) qu'il reste à la vague pour atteindre le rivage.
fn phase_bord(xz: vec2<f32>, trajet: f32) -> f32 {
    let ondulation = perlin3(vec3<f32>(xz.x * 0.015, 1.3, xz.y * 0.015), 0) * 4.0;
    return ondulation - ocean.bord.w * (trajet + ocean.temps);
}

struct Bord {
    deplacement: vec3<f32>,
    pente: vec2<f32>,
    ecume: f32,
    crete: f32,          // crête et face du rouleau qui déferle (masse d'écume en relief)
    zone: f32,           // zone de déferlement (0 au large, 1 là où les vagues ont cassé)
};

fn vagues_bord(xz: vec2<f32>, r: Rivage, profondeur: f32) -> Bord {
    var o: Bord;
    o.deplacement = vec3<f32>(0.0);
    o.pente = vec2<f32>(0.0);
    o.ecume = 0.0;
    o.crete = 0.0;
    o.zone = 0.0;
    let d = r.distance;
    let enveloppe = smoothstep(-170.0, -70.0, d) * (1.0 - smoothstep(15.0, 35.0, d));
    if (enveloppe <= 0.0 || ocean.bord.x <= 0.0 || dot(r.normale, r.normale) == 0.0) {
        return o;
    }
    let n = r.normale;
    // Nombre d'onde local : la vague ralentit (célérité √(g h) en eau peu profonde, bornée par celle du large)
    // et se resserre quand le fond remonte. C'est ce qui la dresse avant qu'elle casse.
    let celerite_large = sqrt(9.81 * max(ocean.bord.y, 1.0) / TAU);
    let k = ocean.bord.w / min(sqrt(9.81 * max(profondeur, 0.15)), celerite_large);
    let th = phase_bord(xz, r.trajet);
    let h = max(profondeur, 0.05);
    var a = ocean.bord.x * clamp(pow(4.0 / h, 0.25), 0.6, 1.7);     // levée de la houle (Green)
    let a_max = 0.39 * h + 0.03;                                     // déferlement (McCowan)
    let deferlement_brut = saturate((a / a_max - 0.7) * 3.0);
    // La hauteur est bornée par la profondeur un peu plus au large (la vague garde son élan : sur une plage
    // raide elle arrive encore haute au bord), puis la vague s'écrase sur les 30 derniers centimètres d'eau.
    let h_amont = max(h, profondeur + r.fond - r.fond_amont);
    // Hauteur inégale le long de la crête : la vague casse par sections, pas d'un bloc.
    let section = 0.85 + 0.15 * perlin3(vec3<f32>(xz.x * 0.07, 7.1, xz.y * 0.07), 0);
    a = min(a, 0.39 * h_amont + 0.03) * section * smoothstep(0.0, 0.3, profondeur) * enveloppe;
    // Berge raide (pente du fond > ~12 %) : clapot réfléchi, pas de rouleau ; sinon la vague se dressait en paroi
    // verticale contre la berge. Même calcul que `rivage::raideur_berge` (PART_AMONT = 0,2).
    let berge = smoothstep(0.12, 0.35, max(r.fond - r.fond_amont, 0.0) / (0.2 * max(ocean.bord.y, 1.0)));
    a *= 1.0 - 0.85 * berge;
    let deferlement = deferlement_brut * (1.0 - berge);
    // Rouleau. En eau peu profonde la vague n'est plus une sinusoïde : sa crête devient pointue et son creux
    // plat (profil (½ + ½ cos θ)ⁿ, n de 1 au large à 4 près du bord, recentré pour garder le niveau moyen), et
    // quand elle déferle elle se penche vers la plage jusqu'à dresser sa face presque à la verticale.
    let raide = saturate(1.0 - h / 3.0);
    let q = mix(0.35, 0.95, raide);
    let s = sin(th);
    let c = cos(th);
    let n_p = mix(1.0, 4.0, raide);
    let base = 0.5 + 0.5 * c;
    let pc = pow(base, n_p);
    let dpc = -0.5 * n_p * pow(base, n_p - 1.0) * s;                 // d(pc)/dθ
    let moyenne2 = pow(n_p, -0.44);                                  // 2 × moyenne de pc sur une période
    // Avancée de la crête (m) : bornée pour que la face reste raide sans approcher la verticale. Au-delà de
    // 0,55, la grille de la mer (un point tous les 0,7 m près du bord) dessine la face en marches d'escalier. 0,89 = plus forte pente du profil pour n = 4.
    let avancee = 0.55 * deferlement * raide * saturate(a / 0.25) / (k * 0.89);
    let horizontal = n * (avancee * pc - q * a * s);
    o.deplacement = vec3<f32>(horizontal.x, a * (2.0 * pc - moyenne2), horizontal.y);
    let etirement = max(1.0 + k * (avancee * dpc - q * a * c), 0.12);
    o.pente = n * (2.0 * a * k * dpc / etirement);
    // Jet de rive.
    let ressac = pow(saturate(0.5 + 0.5 * cos(phase_bord(xz, 0.0))), 1.5);
    o.deplacement.y += ocean.bord.z * (1.0 - 0.7 * berge) * ressac * smoothstep(-70.0, -20.0, d);
    // Écume de déferlement : la crête, toute la face avant du rouleau (côté plage), et la traînée derrière.
    let crete = pow(saturate(c), 6.0);
    // Seul le haut de la face blanchit : le bas du mur reste de l'eau sombre, c'est ce qui le fait voir.
    // Près du bord, le rouleau s'écrase : l'écume dévale toute la face.
    let ecrase = 1.0 - smoothstep(0.35, 1.0, profondeur);
    let face = smoothstep(mix(0.3, 0.02, ecrase), mix(0.62, 0.2, ecrase), pc) * step(0.0, s) * deferlement;
    let derriere = fract(-th / TAU);
    // Là où la vague a de la hauteur, sa crête et le haut de sa face portent une masse d'écume épaisse (`crete`)
    // et le bas du mur reste de l'eau nue ; sur la lame d'eau mince du bord, les vaguelettes ne laissent qu'un
    // réseau d'écume à plat (`ecume`).
    let hauteur = smoothstep(0.1, 0.3, a);
    let front = max(crete, face);
    o.ecume = deferlement * max(front * (1.0 - hauteur) * 0.7, exp(-derriere * 7.0) * 0.8) * enveloppe;
    o.crete = deferlement * front * enveloppe * r.poids * hauteur;
    o.zone = deferlement * enveloppe * r.poids * (1.0 - hauteur * saturate(s * 3.0));
    o.deplacement *= r.poids;
    o.pente *= r.poids;
    o.ecume *= r.poids;
    return o;
}

// Motif « dentelle » de l'écume (réseau de bulles), à un instant donné.
fn dentelle_a(xz: vec2<f32>, t: f32) -> f32 {
    let a = 1.0 - worley3(vec3<f32>(xz * 0.55, t * 0.12), 0);
    let b = 1.0 - worley3(vec3<f32>(xz * 1.7 + 13.0, t * 0.2), 0);
    return saturate(smoothstep(0.25, 0.6, a) * 0.7 + smoothstep(0.3, 0.7, b) * 0.5);
}

// Fondu enchaîné entre t et t + 200 s : continu quand le temps de l'océan reboucle sur 200 s.
fn dentelle(xz: vec2<f32>) -> f32 {
    let f = ocean.temps / 200.0;
    return mix(dentelle_a(xz, ocean.temps), dentelle_a(xz, ocean.temps + 200.0), 1.0 - f);
}

// Worley 2D animé : distances au germe le plus proche (x) et au deuxième (y).
fn aretes(p: vec2<f32>, t: f32, graine: i32) -> vec2<f32> {
    let base = floor(p);
    let i = vec2<i32>(base);
    let f = p - base;
    var d1 = 1e9;
    var d2 = 1e9;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let h = hachage33(vec3<i32>(i.x + x, i.y + y, graine));
            // Les germes oscillent lentement (nombre entier de cycles sur 200 s) : le réseau se déforme sans glisser.
            let germe = vec2<f32>(0.5) + 0.38 * sin(vec2<f32>(t * (8.0 + floor(h.z * 8.0))) + h.xy * TAU);
            let o = vec2<f32>(f32(x), f32(y)) + germe - f;
            let d = dot(o, o);
            if (d < d1) {
                d2 = d1;
                d1 = d;
            } else if (d < d2) {
                d2 = d;
            }
        }
    }
    return vec2<f32>(sqrt(d1), sqrt(d2));
}

// Trous d'un réseau d'écume : l'écume occupe ce qui est loin des germes (les trous sont ronds et de tailles
// variées, les rubans s'épaississent aux jonctions), jusqu'à tout couvrir quand `couverture` vaut 1.
fn rubans(d: vec2<f32>, couverture: f32, ondulation: f32) -> f32 {
    let rayon = mix(0.66, 0.0, couverture) + ondulation;
    // Un peu de l'écart entre les deux germes : les rubans suivent les frontières entre les trous.
    let v = d.x - 0.35 * (d.y - d.x);
    return smoothstep(rayon - 0.1, rayon + 0.1, v + 0.12);
}

// Réseau d'écume : rubans blancs autour de trous (mailles de ~45 cm et ~18 cm), étirés dans le sens du
// va-et-vient de l'eau (la normale au rivage). Au loin, les rubans passent sous le pixel : on rend leur
// couverture moyenne.
fn reseau_ecume(xz: vec2<f32>, normale: vec2<f32>, couverture: f32, distance: f32) -> f32 {
    if (couverture <= 0.02) {
        return 0.0;
    }
    let loin = smoothstep(45.0, 140.0, distance);
    let moyenne = couverture * couverture * 0.8;
    if (loin >= 1.0) {
        return moyenne;
    }
    var n = normale;
    if (dot(n, n) < 1e-4) {
        n = vec2<f32>(0.0, 1.0);
    }
    n = normalize(n);
    // Déformation du repère : sans elle, les mailles ont toutes la même taille (aspect de boue craquelée).
    let q = xz + 0.7 * vec2<f32>(
        perlin3(vec3<f32>(xz.x * 0.5, 4.1, xz.y * 0.5), 0),
        perlin3(vec3<f32>(xz.x * 0.5, 9.3, xz.y * 0.5), 0),
    );
    let p = vec2<f32>(dot(q, vec2<f32>(-n.y, n.x)), dot(q, n) * 0.55);
    // Le temps de l'océan reboucle sur 200 s : phases entières sur cette durée.
    let t = ocean.temps * (TAU / 200.0);
    let ondulation = (bruit_valeur(xz * 2.7) - 0.5) * 0.26 + (bruit_valeur(xz * 9.0) - 0.5) * 0.12;
    let a = rubans(aretes(p * 2.2, t, 7), couverture, ondulation);
    let b = rubans(aretes(p * 5.5 + 5.0, t, 19), couverture * 0.9, ondulation) * smoothstep(0.08, 0.3, couverture);
    // Grain de bulles.
    let grain = mix(0.75, 1.0, bruit_valeur(xz * 21.0));
    // La mousse se défait par endroits : les veines s'effacent par plaques au lieu de former un filet régulier.
    let defait = mix(0.25, 1.0, smoothstep(0.3, 0.65, bruit_valeur(xz * 0.8 + 31.0) * 0.6 + bruit_valeur(xz * 2.1) * 0.4));
    return mix(saturate(max(a, b * 0.85) * grain * defait), moyenne, loin);
}

// Poids de la FFT selon la distance : x = plus petite cascade dans le déplacement, y = toutes les cascades.
fn poids_fft(distance: f32) -> vec2<f32> {
    let actif = ocean.tailles.w;
    return vec2<f32>(
        1.0 - smoothstep(ocean.lod_proche, ocean.lod_proche * 3.0, distance),
        1.0 - smoothstep(ocean.lod_loin * 0.7, ocean.lod_loin, distance),
    ) * actif;
}

// Déplacement FFT (xyz) et écume (w) en un point au repos.
fn deplacement_cascades(xz: vec2<f32>, distance: f32) -> vec4<f32> {
    let w = poids_fft(distance);
    if (w.y <= 0.0) {
        return vec4<f32>(0.0);
    }
    let d0 = textureSampleLevel(deplacement_fft, echantillonneur, xz / ocean.tailles.x, 0, 0.0);
    let d1 = textureSampleLevel(deplacement_fft, echantillonneur, xz / ocean.tailles.y, 1, 0.0);
    let d2 = textureSampleLevel(deplacement_fft, echantillonneur, xz / ocean.tailles.z, 2, 0.0);
    let d = d0.xyz + d1.xyz + d2.xyz * w.x;
    return vec4<f32>(d * w.y, saturate(d0.w + d1.w + d2.w) * w.y);
}

struct Gerstner {
    deplacement: vec3<f32>,
    normale: vec3<f32>,
    crete: f32,          // compression horizontale (proche de 1 sur les crêtes qui se replient)
};

fn gerstner(xz: vec2<f32>) -> Gerstner {
    var g: Gerstner;
    g.deplacement = vec3<f32>(0.0);
    var n = vec3<f32>(0.0, 1.0, 0.0);
    var compression = 0.0;
    for (var i = 0; i < 4; i++) {
        let a = ocean.vague_a[i];
        let b = ocean.vague_b[i];
        let d = a.xy;
        let k = a.z;
        let amp = b.x;
        let q = b.y;
        let th = k * dot(d, xz) - a.w * ocean.temps + b.z;
        let s = sin(th);
        let c = cos(th);
        g.deplacement += vec3<f32>(q * amp * d.x * c, amp * s, q * amp * d.y * c);
        n -= vec3<f32>(d.x * k * amp * c, q * k * amp * s, d.y * k * amp * c);
        compression += q * k * amp * s;
    }
    g.normale = normalize(n);
    g.crete = compression;
    return g;
}

struct Sommet {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
};

@vertex
fn vertex(s: Sommet) -> VertexOutput {
    var out: VertexOutput;
    let u = s.position.xz;
    // Répartition radiale : dense au centre, lâche au bord.
    let u2 = u * u;
    let local = ocean.rayon * (ocean.part_lineaire * u + (1.0 - ocean.part_lineaire) * u * u2 * u2);
    // Alignement sur la cellule centrale pour limiter le « nagement » quand la caméra bouge.
    let cellule = ocean.rayon * ocean.part_lineaire * 2.0 / ocean.quads;
    let camera = view.world_position;
    let xz = floor(camera.xz / cellule) * cellule + local;

    let g = gerstner(xz);
    let fft = deplacement_cascades(xz, length(xz - camera.xz)).xyz;
    var depl = g.deplacement + fft;
    let riv = lire_rivage(xz);
    if (riv.poids > 0.0) {
        let profondeur = ocean.niveau - riv.fond;
        let b = vagues_bord(xz, riv, profondeur);
        depl = g.deplacement * mix(1.0, attenuation_houle(profondeur, ocean.amplitude_houle), riv.poids)
            + fft * mix(1.0, attenuation_houle(profondeur, ocean.amplitude_mer_du_vent), riv.poids)
            + b.deplacement;
        // Bouillonnement : la masse d'écume du rouleau est bosselée (grandes bosses seulement, à l'échelle de la
        // grille). Seulement à l'image : la bouée et le son suivent la vague lisse.
        depl.y += b.crete * 0.38 * (bruit_valeur(xz * 0.8 + vec2<f32>(0.0, ocean.temps * 1.5)) - 0.3);
    }
    let monde = vec3<f32>(xz.x, ocean.niveau, xz.y) + depl;
    out.world_position = vec4<f32>(monde, 1.0);
    out.position = position_world_to_clip(monde);
    out.world_normal = g.normale;
@if(VERTEX_UVS_A)
    out.uv = xz;
@if(VERTEX_UVS_B)
    out.uv_b = xz;
@if(VERTEX_TANGENTS)
    out.world_tangent = vec4<f32>(1.0, 0.0, 0.0, 1.0);
@if(VERTEX_COLORS)
    out.color = vec4<f32>(1.0);
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = s.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = 0;
    return out;
}

fn hachage(x_in: u32) -> u32 {
    var x = x_in;
    x ^= x >> 16u; x *= 0x7feb352du;
    x ^= x >> 15u; x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}
fn valeur(c: vec2<i32>) -> f32 {
    return f32(hachage(u32(c.x) ^ hachage(u32(c.y) ^ 0x5bd1e995u)) & 0xFFFFu) / 65535.0;
}
fn bruit_valeur(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(valeur(i), valeur(i + vec2<i32>(1, 0)), u.x),
        mix(valeur(i + vec2<i32>(0, 1)), valeur(i + vec2<i32>(1, 1)), u.x),
        u.y,
    );
}

// Ronds des impacts de pluie sur l'eau : anneaux qui s'élargissent (jusqu'à ~35 cm), une goutte par cellule et par
// période. Renvoie la pente ajoutée. Le temps de l'océan boucle sur 200 s : 240 périodes entières, pas de saut.
fn ronds_pluie(xz: vec2<f32>, temps: f32) -> vec2<f32> {
    var grad = vec2<f32>(0.0);
    for (var couche = 0; couche < 2; couche++) {
        let p = xz * (2.5 + f32(couche) * 1.3) + f32(couche) * 17.0;
        let cellule = vec2<i32>(floor(p));
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let c = cellule + vec2<i32>(x, y);
                let h = hachage(u32(c.x) ^ hachage(u32(c.y) ^ hachage(u32(couche) + 77u)));
                let hx = f32(h & 0xFFFFu) / 65535.0;
                let hy = f32((h >> 16u) & 0xFFFFu) / 65535.0;
                let hz = f32(hachage(h) & 0xFFFFu) / 65535.0;
                let t = fract(temps * 1.2 + hz);
                let dv = p - (vec2<f32>(c) + vec2<f32>(hx, hy));
                let r = length(dv);
                let anneau = r - t * 0.9;
                let onde = sin(anneau * 40.0) * exp(-anneau * anneau * 400.0) * (1.0 - t) * (1.0 - t);
                grad += dv / max(r, 1e-3) * onde;
            }
        }
    }
    return grad;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    // Jamais d'eau dans une coque (pont, pavois, cale) : la vague s'arrête au bordé.
    if (dans_une_coque(in.world_position.xyz)) {
        discard;
    }
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    // Point au repos approché (on retire le déplacement horizontal de la houle), puis normale par pixel.
    let monde = in.world_position.xyz;
    let distance = length(view.world_position - monde);
    var repos = monde.xz;
    for (var i = 0; i < 2; i++) {
        let d = gerstner(repos).deplacement;
        repos = monde.xz - d.xz;
    }
    let g = gerstner(repos);
    // Pente de la houle.
    var pente = vec2<f32>(-g.normale.x, -g.normale.z) / max(g.normale.y, 0.05);
    // Pente des cascades FFT, gardée à part : en eau peu profonde, elle a sa propre atténuation.
    var pente_fft = vec2<f32>(0.0);
    // Pentes des cascades FFT, les petites atténuées au loin (anti-crénelage).
    let w = poids_fft(distance);
    var ecume_fft = 0.0;
    if (ocean.tailles.w > 0.0) {
        let n0 = textureSample(derivees_fft, echantillonneur, repos / ocean.tailles.x, 0);
        let n1 = textureSample(derivees_fft, echantillonneur, repos / ocean.tailles.y, 1);
        let n2 = textureSample(derivees_fft, echantillonneur, repos / ocean.tailles.z, 2);
        let f1 = 1.0 - smoothstep(150.0, 1200.0, distance);
        let f2 = 1.0 - smoothstep(25.0, 150.0, distance);
        let s = n0.xy + n1.xy * f1 + n2.xy * f2;
        let jx = n0.z + n1.z * f1 + n2.z * f2;
        let jz = n0.w + n1.w * f1 + n2.w * f2;
        pente_fft = vec2<f32>(s.x / max(1.0 + jx, 0.2), s.y / max(1.0 + jz, 0.2)) * max(w.y, 0.35);
        ecume_fft = deplacement_cascades(repos, distance).w;
    }
    // Rivage : houle atténuée en eau peu profonde, pente et écume des vagues de bord.
    let riv = lire_rivage(repos);
    var ecume_bord = 0.0;
    var creux = 0.0;
    var eau = 1e4;
    if (riv.poids > 0.0) {
        let profondeur = ocean.niveau - riv.fond;
        let b = vagues_bord(repos, riv, profondeur);
        pente = pente * mix(1.0, attenuation_houle(profondeur, ocean.amplitude_houle), riv.poids)
            + pente_fft * mix(1.0, attenuation_houle(profondeur, ocean.amplitude_mer_du_vent), riv.poids)
            + b.pente;
        pente_fft = vec2<f32>(0.0);
        // Relief de la masse d'écume du rouleau : elle est bosselée, pas lisse.
        // La masse d'écume est un nuage de bulles qui diffuse la lumière : elle reste claire même sur la face du
        // rouleau tournée à l'opposé du soleil. On l'éclaire comme une surface presque à plat, bosselée.
        pente *= 1.0 - 0.75 * smoothstep(0.3, 0.55, b.crete);
        if (b.crete > 0.02) {
            let pas = 0.12;
            let q0 = repos * 2.4 + vec2<f32>(0.0, ocean.temps * 2.1);
            let h0 = bruit_valeur(q0) + 0.5 * bruit_valeur(q0 * 2.7);
            let hx = bruit_valeur(q0 + vec2<f32>(pas, 0.0)) + 0.5 * bruit_valeur((q0 + vec2<f32>(pas, 0.0)) * 2.7);
            let hz = bruit_valeur(q0 + vec2<f32>(0.0, pas)) + 0.5 * bruit_valeur((q0 + vec2<f32>(0.0, pas)) * 2.7);
            pente += vec2<f32>(hx - h0, hz - h0) / pas * 0.35 * b.crete;
            // Aspect « chou-fleur » : des bosses rondes claires dans des creux plus sombres (cellules de Worley à
            // deux échelles, qui bouillonnent), visibles même quand la lumière est plate.
            let t_b = ocean.temps * (TAU / 200.0) * 6.0;
            let c1 = aretes(repos * 1.3, t_b, 3);
            let c2 = aretes(repos * 3.7 + 9.0, t_b * 1.7, 5);
            // Ombre douce loin des germes, et non un trait aux frontières (qui dessine un mur de pierres).
            let sillons = smoothstep(0.2, 0.75, c1.x) * 0.65 + smoothstep(0.2, 0.75, c2.x) * 0.35;
            creux = sillons * smoothstep(0.3, 0.55, b.crete);
        }
        // Hauteur d'eau au-dessus du fond, sous ce pixel.
        eau = max(monde.y - lire_rivage(monde.xz).fond, 0.0);
        let lace = dentelle(repos);
        let surf = 1.0 - smoothstep(0.0, 1.3, eau);
        // Pulsation quantifiée (29 cycles sur 200 s) pour boucler avec le temps de l'océan.
        let respiration = 0.55 + 0.45 * sin(ocean.temps * (29.0 * TAU / 200.0)
            + perlin3(vec3<f32>(monde.xz * 0.15, 0.7), 0) * 4.5);
        // Écume du rivage, d'après l'observation d'une vraie plage : un réseau de filaments blancs autour de
        // trous où l'on voit le fond, dense sur la lame d'eau mince qui court sur le sable, de plus en plus lâche
        // vers le large ; un bourrelet blanc plein au front du jet de rive ; rien au-delà des vagues qui cassent.
        // `couverture` dit quelle part de la surface l'écume occupe : elle règle la largeur des filaments.
        let mince = 1.0 - smoothstep(0.0, 0.25, eau);
        // Dans toute la zone où les vagues ont cassé, il reste de l'écume en réseau entre deux rouleaux ; seule la
        // crête et le haut de la face du rouleau sont blancs pleins.
        // Par plaques : la nappe d'eau mince qui couvre le sable n'est pas uniformément couverte d'écume.
        let plaques = mix(0.2, 1.0, smoothstep(0.3, 0.7, perlin3(vec3<f32>(repos.x * 0.22, ocean.temps * 0.05, repos.y * 0.22), 0) * 0.5 + 0.5));
        let residu = max(max(mince * 0.38 * plaques, surf * respiration * 0.22), max(b.ecume * (0.42 + 0.14 * lace), b.zone * 0.16));
        let couverture = saturate(min(residu, 0.38));
        // Masse blanche du rouleau : pleine, sans trous, avec un bord déchiqueté.
        // Bord déchiqueté : des langues d'écume descendent sur la face, des trous s'ouvrent à l'arrière.
        let dechire = (lace - 0.5) * 0.3 + (bruit_valeur(repos * 1.6 + vec2<f32>(0.0, ocean.temps * 0.9)) - 0.5) * 0.5;
        let masse = smoothstep(0.3, 0.5, b.crete + dechire);
        let bourrelet = 1.0 - smoothstep(0.004, 0.012 + 0.01 * lace, eau);
        // Motif posé sur la surface au repos : sur la face dressée du rouleau, les coordonnées du monde ne varient
        // presque plus avec la hauteur et le motif s'étirerait en rayures verticales.
        ecume_bord = max(max(reseau_ecume(repos, riv.normale, couverture, distance), bourrelet), masse) * riv.poids;
    }
    // Pluie : ronds d'impact près de la caméra (au-delà, ils sont plus petits qu'un pixel : la rugosité prend
    // le relais, plus bas).
    // Hors de la grille du rivage, la pente FFT n'a pas encore été ajoutée.
    pente += pente_fft;
    let pres_pluie = ocean.pluie * (1.0 - smoothstep(18.0, 40.0, distance));
    if (pres_pluie > 0.01) {
        pente += ronds_pluie(monde.xz, ocean.temps) * pres_pluie * 0.9;
    }
    var n = normalize(vec3<f32>(-pente.x, 1.0, -pente.y));
    // Lissage lointain : la normale moyenne d'un pixel lointain tend vers le haut.
    n = normalize(mix(n, vec3<f32>(0.0, 1.0, 0.0), saturate(distance / 12000.0)));
    pbr_input.N = n;
    pbr_input.world_normal = n;

    // Rugosité : un peu plus forte au loin et par vent fort.
    // Sous la pluie, des milliers d'impacts dépolissent la surface : la mer devient plus mate.
    pbr_input.material.perceptual_roughness = mix(0.04, 0.16, saturate(distance / 3000.0)) + ocean.vent * 0.003
        + ocean.pluie * 0.07;

    // Diffusion sous la surface : la lumière du soleil entre dans la vague, se diffuse et ressort turquoise par les
    // crêtes minces, surtout à contre-jour (le regard vers le soleil) et sur la face tournée vers l'œil. C'est elle
    // qui donne au large son bleu vivant ; ajoutée après l'éclairage (le Lambert du PBR l'éteindrait à contre-jour).
    var diffusion = 0.0;
    var lumiere_soleil = vec3<f32>(0.0);
    if (lights.n_directional_lights > 0u) {
        let soleil = lights.directional_lights[0];
        let L = soleil.direction_to_light;
        let V = normalize(view.world_position - monde);
        let haut_vague = saturate((monde.y - ocean.niveau)
            / max(ocean.amplitude_houle + ocean.amplitude_mer_du_vent, 0.3) * 0.5 + 0.5);
        let vers_soleil = saturate(dot(normalize(-V.xz + vec2<f32>(1e-5)), normalize(L.xz + vec2<f32>(1e-5))));
        let face = saturate(dot(n, V));
        diffusion = haut_vague * haut_vague * (0.25 + 0.75 * pow(vers_soleil, 3.0)) * mix(0.4, 1.0, face)
            * smoothstep(-0.02, 0.12, L.y) * (1.0 - smoothstep(400.0, 2500.0, distance));
        lumiere_soleil = soleil.color.rgb;
    }

    // Eau peu profonde : on voit le fond à travers une couche absorbante (le rouge est absorbé d'abord).
    if (eau < 1e3) {
        let fond = ocean.couleur_fond.rgb * exp(-eau * vec3<f32>(0.6, 0.14, 0.1));
        pbr_input.material.base_color = vec4<f32>(
            mix(pbr_input.material.base_color.rgb, fond, exp(-eau * 0.28)),
            1.0,
        );
    }

    // Écume : crêtes qui se replient (jacobien FFT, et compression de la houle), en motif de dentelle.
    let motif = bruit_valeur(monde.xz * 0.8 + ocean.temps * 0.05) * 0.6 + bruit_valeur(monde.xz * 3.1) * 0.4;
    // Compression de la houle : la somme des Q k a des 4 vagues ne dépasse pas 0,6 (0,15 par vague) ; avec un vent
    // de tempête (Q jusqu'à 2,5, voir `houle::raideur_max`), les plus hautes crêtes atteignent 0,25 à 0,4 et y
    // déferlent : écume en tête de crête seulement (un seuil à 0,18 couvrait des plaques entières). Le seuil de 0,45 d'avant n'était jamais atteint (0,15 au plus, Q ≤ 1).
    let ecume_houle = max(
        saturate((g.crete - 0.45) * 2.5) * smoothstep(4.0, 12.0, ocean.vent),
        saturate((g.crete - 0.24) * 6.0) * smoothstep(16.0, 26.0, ocean.vent),
    );
    // Mer de tempête (vent de 15 à 26 m/s) : moutons sur les plus hautes crêtes, traînées d'écume dans le sens du
    // vent, crêtes translucides, voile d'embruns au ras de l'eau. Rien par vent modéré.
    let tempete = smoothstep(15.0, 26.0, ocean.vent);
    var ecume_tempete = 0.0;
    var translucide = 0.0;
    var voile = 0.0;
    if (tempete > 0.0) {
        // La vague dominante (indice 0) va dans le sens du vent.
        let dv = ocean.vague_a[0].xy;
        let travers = vec2<f32>(-dv.y, dv.x);
        let le_long = dot(repos, travers);
        let dans_le_vent = dot(repos, dv);
        // Hauteur relative à la plus haute crête possible de la houle : ~0,4 pour une vague ordinaire, 0,6 à 0,9
        // pour les grosses vagues des groupes.
        let h_rel = (monde.y - ocean.niveau) / max(ocean.amplitude_houle, 0.3);
        let crete_haute = smoothstep(0.38, 0.72, h_rel);
        // Pente dans le sens du vent : < 0 sur la face avant (la surface descend dans le sens de la marche), > 0 sur
        // le dos.
        let pente_vent = dot(pente, dv);
        // Moutons : la crête des grosses vagues déferle par sections (bruit fixe le long de la crête : les sections
        // changent d'une vague à l'autre) ; l'écume dévale le haut de la face avant.
        let sections = smoothstep(0.38, 0.62, bruit_valeur(vec2<f32>(le_long * 0.045, dans_le_vent * 0.012)) * 0.7
            + bruit_valeur(repos * 0.13) * 0.3);
        let face_avant = smoothstep(0.0, -0.3, pente_vent) * smoothstep(0.5, 0.8, h_rel);
        let deferle = crete_haute * max(smoothstep(0.1, 0.28, g.crete), face_avant) * sections;
        // Traînées (Beaufort 9 et plus) : bandes fines à ~3 m d'écart, étirées sur ~30 m dans le sens du vent,
        // ondulées, par plaques ; plus marquées sur le dos des vagues. Au loin, leur couverture moyenne.
        let q = vec2<f32>(le_long * 0.33 + bruit_valeur(repos * 0.02) * 6.0, dans_le_vent * 0.03);
        let fil = bruit_valeur(q) * 0.65 + bruit_valeur(q * vec2<f32>(2.3, 1.7) + 7.0) * 0.35;
        let plaques = smoothstep(0.3, 0.7, bruit_valeur(repos * 0.012 + 3.0));
        let trainees = mix(smoothstep(0.6, 0.8, fil), 0.12, smoothstep(90.0, 400.0, distance)) * plaques
            * (0.45 + 0.55 * saturate(pente_vent * 5.0 + 0.5)) * smoothstep(19.0, 28.0, ocean.vent);
        ecume_tempete = saturate(max(deferle, trainees * 0.75)) * tempete;
        // Crête mince et raide : la lumière du ciel la traverse (vert-bleu clair), même sans soleil.
        translucide = crete_haute * smoothstep(0.05, 0.3, length(pente)) * tempete;
        // Voile d'embruns arrachés aux crêtes : la mer blanchit au loin et au-dessus des moutons.
        voile = tempete * (0.5 * (1.0 - exp(-distance / 900.0)) + 0.3 * deferle);
    }
    let uv_sillage = (monde.xz-zone_sillages.xy)*zone_sillages.z;
    var ecume_sillage = 0.0;
    if (zone_sillages.w>0.0 && all(uv_sillage>=vec2<f32>(0.0)) && all(uv_sillage<=vec2<f32>(1.0))) {
        let bord_sillage = smoothstep(0.0,0.04,uv_sillage.x)*smoothstep(0.0,0.04,uv_sillage.y)
            *smoothstep(0.0,0.04,1.0-uv_sillage.x)*smoothstep(0.0,0.04,1.0-uv_sillage.y);
        ecume_sillage = textureSampleLevel(carte_sillages,filtre_sillages,uv_sillage,0.0).r
            *mix(0.6,1.0,smoothstep(0.25,0.7,motif))*bord_sillage;
    }
    let ecume = saturate(max(max(max(max(ecume_fft * mix(0.5, 1.2, motif), ecume_houle * smoothstep(0.35, 0.75, motif)), ecume_bord),ecume_sillage), ecume_tempete * mix(0.7, 1.0, motif)) * ocean.ecume);
    if (ecume > 0.0) {
        pbr_input.material.base_color = vec4<f32>(
            // Les creux de la masse d'écume du rouleau sont un peu plus sombres : c'est ce qui lui donne du volume.
            mix(pbr_input.material.base_color.rgb, vec3<f32>(0.93, 0.95, 0.96) * (1.0 - 0.28 * creux), ecume),
            1.0,
        );
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.8, ecume);
    }

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    // Diffusion turquoise des crêtes (voir plus haut), ni sous l'écume ni sur un fond visible.
    let turquoise = vec3<f32>(0.004, 0.045, 0.040) * diffusion * (1.0 - ecume) * (1.0 - exp(-eau * 0.5));
    out.color = vec4<f32>(out.color.rgb + turquoise * lumiere_soleil * view.exposure, out.color.a);
    // L'écume est un amas de bulles qui diffuse la lumière de tout le ciel : elle ne descend pas sous cette
    // luminance, même à l'ombre ou sous un ciel d'orage (sinon elle se confond avec l'eau grise).
    let plancher = vec3<f32>(0.93, 0.95, 0.96) * (ocean.lueur_ecume * view.exposure) * (1.0 - 0.28 * creux);
    out.color = vec4<f32>(mix(out.color.rgb, max(out.color.rgb, plancher), ecume), out.color.a);
    // Mer de tempête : crêtes translucides (lumière du ciel diffusée dans l'eau mince), puis voile d'embruns.
    let ciel = ocean.lueur_ecume * view.exposure;
    out.color = vec4<f32>(out.color.rgb + vec3<f32>(0.03, 0.16, 0.15) * translucide * (1.0 - ecume) * ciel, out.color.a);
    out.color = vec4<f32>(mix(out.color.rgb, vec3<f32>(0.80, 0.84, 0.86) * ciel, voile), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}

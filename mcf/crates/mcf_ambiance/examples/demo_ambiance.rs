//! Démo d'ambiance (chantier E-9, étape A1, `mcf/docs/ambiance.md`) : scènes de référence en blocs simples, caméra
//! et heure fixes, pour les captures de départ et le coût GPU par passe.
//!
//! ```text
//! cargo run -p mcf_ambiance --example demo_ambiance --release -- --scene s1
//! cargo run -p mcf_ambiance --example demo_ambiance --release -- --scene s2 --tonemap agx
//! cargo run -p mcf_ambiance --example demo_ambiance --release -- --scene s1 --mesure --duree 30
//! ```
//!
//! - `s1` : feu de camp, campagne, nuit claire (lune). Flamme en bloc émissif, lumière du feu qui vacille avec une
//!   ombre, personnages et arbres en blocs.
//! - `s2` : rue de ville, nuit, pluie (`mcf_meteo`). Lampadaires (ombres sur les 4 plus proches seulement),
//!   fenêtres éclairées (choix stable par bâtiment), enseigne, voiture phares allumés, chaussée lisse.
//!   `--sol-meteo` : chaussée en matériau météo du jeu (`mcf_meteo::MateriauMeteo` : asphalte sec mouillé par la
//!   pluie, flaques, ondes des impacts de pluie dans les flaques) à la place de la chaussée lisse fixe.
//! - `ny` : scène de référence de C-2026-12-11-LUMIERE, rue de New York la nuit après la pluie. Chaussée mouillée,
//!   plaque d'égout et cheminée de chantier qui fument, enseignes au néon (« HOTEL » vertical avec une lettre qui
//!   meurt, « BAR », « OPEN » qui clignote, « PIZZA » fatigué), lampadaires, vitrines, feu rouge, taxi.
//!   `--avant` : la même scène avec les moyens d'avant l'étape 1 (néons fixes, ombres fixes sur les 4 lampadaires
//!   les plus proches, pas de vapeur) : planche avant / après et mesure sur le même exe.
//! - `aube` et `ville` (étape 2 de C-2026-12-11-LUMIERE, module `jour`) : lever du soleil sur une lisière et une
//!   vallée brumeuse, coucher du soleil sur une ville. Ciel physique, rayons du soleil, nappes de brume
//!   (`mcf_ambiance::brume`). `--avant` : sans brume volumétrique ni rayons, ciel de Bevy tel quel
//!   (`--avant --aerosols 10` : ciel actuel de l'éditeur). Réglages :
//!   `--soleil <hauteur>,<azimut>`, `--aerosols <×air pur>`, `--densite-brume <facteur>`, `--pas-brume <n>`,
//!   `--brume-demi` (brume en demi-résolution, budget de C-2026-12-11 point 3), `--pose px,py,pz,vx,vy,vz`
//!   (caméra libre, toutes les scènes), `--viewport x,y,l,h` (la caméra ne dessine que ce rectangle de la fenêtre,
//!   en pixels physiques, comme la vue 3D de l'éditeur : essai du `[bevy-patch]` du viewport de la brume).
//! - Cycle jour / nuit (étape 3, lot 3d) : `--heure <h>` (heure solaire décimale, 19.5 = 19 h 30), `--jour <n>`
//!   (jour de l'année, 79 = 21 mars par défaut), `--vitesse <× jeu>` (0 par défaut = heure figée ; 1 = règle du jeu,
//!   1 jour en 48 min ; 120 = 1 h de jeu par seconde). Avec `--heure` : `HeureDuMonde` insérée, ciel étoilé
//!   (`EtoilesDuCycle`), exposition qui suit le soleil (`ExpositionDuCycle`, sauf avec `--ev`). `aube` et `ville` :
//!   soleil et lune du cycle (`--soleil` ignoré), nuit lisible (`NuitLisibleDuCycle` : plancher bleuté du ciel de
//!   nuit, plus fort sous la lune, exposition de nuit plafonnée) ; nappes de `aube` en brume du matin (`BrumeDuMatin`). `ny` : ciel
//!   physique, soleil et lune du cycle à la place du ciel noir et du brouillard fixe ; lampadaires, vitrines et
//!   enseignes allumés selon le soleil (`AllumageDeNuit`), pas de sondes de reflet par défaut (capturées une seule
//!   fois, elles ne suivent pas l'heure). Planche des 8 heures : `ny --heure 5`, 7, 10, 13, 18, 19.5, 21, 0.
//!
//! Options : `--tonemap tony|agx|aces` (comparaison, brique 1), `--ev <ev100>` (exposition fixe), `--mesure`
//! (parcours caméra lent puis `passes.csv` dans `mcf/bench/results/<date>_ambiance_<scène>_<tonemap>/`), `--duree`,
//! `--largeur`, `--hauteur`, `--position x,y` (coin de la fenêtre dès sa création : `-4000,0` = hors écran pour une
//! mesure sur le PC d'Aroun), `--reflets ssr|aucun` (reflets écran en rendu différé + SMAA ; `aucun` par défaut :
//! SSR refusé pour son grain, #188), `--sondes oui|non` (sondes de reflet de `mcf_ambiance::sondes` le long de la
//! rue ; `oui` par défaut dans `ny` sans `--avant`), `--aa smaa|taa`
//! (avec les reflets ; SMAA par défaut), `--ssr-max <rugosité>` (début de l'effacement du SSR, 0,32), `--ssr-pas <n>` (16),
//! `--ssr-epaisseur <m>` (0,25), `--lampes point|spot` (lampadaires de S2), `--clustering cpu|gpu` (tri des lumières). Capture : `MCF_CAPTURE=<chemin.png>` (après `MCF_IMAGES` images, 600 par défaut), puis
//! la démo se ferme. `--hors-ecran` : rendu dans une image, sans fenêtre (serveur sans écran : captures et
//! contrôle des shaders, jamais de mesure de coût).
//!
//! Ce qui manque encore (étapes suivantes) : particules, vraies flammes, fumée, braises (A2-A3) ; sol mouillé avec
//! reflets ailleurs que dans `ny`, halos dans la pluie (A4) ; étoiles, exposition automatique (A5). Les gouttes de
//! `s2` et leurs éclaboussures sont éclairées par les lampadaires (`mcf_meteo`, lumières des grappes). Ne mesurer que
//! sur un vrai GPU.

use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::math::ops;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{PresentMode, WindowResolution};
use mcf_ambiance::cycle::HeureDuMonde;
use mcf_ambiance::cycle::etoiles::EtoilesDuCycle;
use mcf_ambiance::cycle::rendu::{ExpositionDuCycle, NuitLisibleDuCycle};
use mcf_ambiance::lumieres::{AllumageDeNuit, LumiereLocale, Motif, TubeLumineux};
use mcf_ambiance::particules::{EmetteurParticules, McfParticulesPlugin, Prereglage, VentParticules};
use mcf_ambiance::{LumiereVacillante, McfAmbiancePlugin};
use mcf_bench::{BenchCamera, BenchPlugin, BenchSettings, CameraKey, CameraPath};
use mcf_meteo::{
    CarteAbris, ChangerMeteo, EclaboussuresPluie, MateriauMeteo, McfMateriauMeteoPlugin, McfMeteoPlugin,
    McfPrecipitationsPlugin, PresetMeteo, SourceFond, materiau_meteo,
};

#[path = "jour/mod.rs"]
mod jour;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scene {
    S1,
    S2,
    Ny,
    Aube,
    Ville,
}

#[derive(Resource, Debug, Clone)]
struct Args {
    scene: Scene,
    tonemap: Tonemapping,
    nom_tonemap: String,
    ev100: Option<f32>,
    /// Lampadaires de S2 en lumières ponctuelles au lieu de spots (diagnostic, comparaison de coût).
    lampes_ponctuelles: bool,
    /// Tri des lumières sur le CPU au lieu du GPU (diagnostic des spots, Bevy 0.20).
    clustering_cpu: bool,
    /// Scène `ny` avec les moyens d'avant l'étape 1 (planche avant / après).
    avant: bool,
    /// Rendu dans une image, sans fenêtre.
    hors_ecran: bool,
    mesure: bool,
    duree: f32,
    largeur: u32,
    hauteur: u32,
    /// Coin haut gauche de la fenêtre, en pixels de l'écran, dès sa création (`--position -4000,0` : fenêtre hors
    /// écran pour une mesure sur le PC d'Aroun, sans jamais apparaître devant lui).
    position: Option<IVec2>,
    /// Reflets écran (SSR, rendu différé). Refusés par défaut (grain, #188) : `--reflets ssr` pour les essais.
    reflets: bool,
    /// Sondes de reflet le long de la rue (`ny`). Par défaut : dans `ny` sans `--avant`.
    sondes: bool,
    /// Avec les reflets : TAA au lieu de SMAA (`--aa taa`). Le SSR de Bevy tire ses rayons au hasard (bruit bleu)
    /// et compte sur TAA pour lisser ce bruit : avec SMAA, le grain reste à l'image.
    taa: bool,
    /// Rugosité à partir de laquelle le SSR s'efface (`--ssr-max`, éteint à +0,10). 0,32 par défaut.
    ssr_max: f32,
    /// Pas de la marche du rayon SSR (`--ssr-pas`, 16 par défaut).
    ssr_pas: u32,
    /// Épaisseur supposée des surfaces du tampon de profondeur, en mètres (`--ssr-epaisseur`, 0,25 par défaut).
    ssr_epaisseur: f32,
    /// Scènes de jour : soleil (hauteur, azimut en degrés), sinon celui de la scène.
    soleil: Option<Vec2>,
    /// Scènes de jour : aérosols (× air pur), sinon ceux de la scène.
    aerosols: Option<f32>,
    /// Scènes de jour : facteur sur la densité des nappes de brume (1 par défaut).
    densite_brume: f32,
    /// Scènes de jour : pas de la marche de rayon de la brume (64 par défaut, celui de Bevy).
    pas_brume: u32,
    /// Scènes de jour : brume calculée en demi-résolution puis agrandie (`--brume-demi`, `[bevy-patch]`).
    brume_demi: bool,
    /// S2 : chaussée en matériau météo du jeu (mouillage, flaques, ondes de pluie), `--sol-meteo`.
    sol_meteo: bool,
    /// Pose libre de la caméra (position, point visé), à la place de celle de la scène.
    pose: Option<(Vec3, Vec3)>,
    /// Rectangle de la fenêtre où la caméra dessine (x, y, largeur, hauteur en pixels physiques).
    viewport: Option<UVec4>,
    /// Cycle jour / nuit : heure solaire de départ, dans [0, 24). `None` : lumière fixe de la scène.
    heure: Option<f32>,
    /// Cycle jour / nuit : jour de l'année (79 = 21 mars).
    jour: u32,
    /// Cycle jour / nuit : vitesse en multiple de la règle du jeu (0 = heure figée).
    vitesse: f32,
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut a = Self {
            scene: Scene::S1,
            tonemap: Tonemapping::TonyMcMapface,
            nom_tonemap: "tony".to_owned(),
            ev100: None,
            lampes_ponctuelles: false,
            clustering_cpu: false,
            avant: false,
            hors_ecran: false,
            mesure: false,
            duree: 30.0,
            largeur: 1920,
            hauteur: 1080,
            position: None,
            reflets: false,
            sondes: false,
            taa: false,
            ssr_max: 0.32,
            ssr_pas: 16,
            ssr_epaisseur: 0.25,
            soleil: None,
            aerosols: None,
            densite_brume: 1.0,
            pas_brume: 64,
            brume_demi: false,
            sol_meteo: false,
            pose: None,
            viewport: None,
            heure: None,
            jour: 79,
            vitesse: 0.0,
        };
        let mut sondes = None;
        let mut it = std::env::args().skip(1);
        while let Some(option) = it.next() {
            let mut valeur = |nom: &str| it.next().ok_or_else(|| format!("valeur manquante après {nom}"));
            match option.as_str() {
                "--scene" => {
                    a.scene = match valeur("--scene")?.as_str() {
                        "s1" => Scene::S1,
                        "s2" => Scene::S2,
                        "ny" => Scene::Ny,
                        "aube" => Scene::Aube,
                        "ville" => Scene::Ville,
                        v => return Err(format!("scène inconnue : {v} (s1, s2, ny, aube, ville)")),
                    }
                }
                "--tonemap" => {
                    let v = valeur("--tonemap")?;
                    a.tonemap = match v.as_str() {
                        "tony" => Tonemapping::TonyMcMapface,
                        "agx" => Tonemapping::AgX,
                        "aces" => Tonemapping::AcesFitted,
                        _ => return Err(format!("tonemap inconnu : {v} (tony, agx, aces)")),
                    };
                    a.nom_tonemap = v;
                }
                "--ev" => a.ev100 = Some(nombre::<f32>(&valeur("--ev")?)?.clamp(-6.0, 20.0)),
                "--lampes" => {
                    a.lampes_ponctuelles = match valeur("--lampes")?.as_str() {
                        "point" => true,
                        "spot" => false,
                        autre => return Err(format!("--lampes : point ou spot, pas {autre}")),
                    }
                }
                "--clustering" => {
                    a.clustering_cpu = match valeur("--clustering")?.as_str() {
                        "cpu" => true,
                        "gpu" => false,
                        autre => return Err(format!("--clustering : cpu ou gpu, pas {autre}")),
                    }
                }
                "--avant" => a.avant = true,
                "--brume-demi" => a.brume_demi = true,
                "--sol-meteo" => a.sol_meteo = true,
                "--hors-ecran" => a.hors_ecran = true,
                "--mesure" => a.mesure = true,
                "--duree" => a.duree = nombre::<f32>(&valeur("--duree")?)?.clamp(10.0, 3600.0),
                "--largeur" => a.largeur = nombre::<u32>(&valeur("--largeur")?)?.clamp(320, 7680),
                "--hauteur" => a.hauteur = nombre::<u32>(&valeur("--hauteur")?)?.clamp(240, 4320),
                "--position" => a.position = Some(position(&valeur("--position")?)?),
                "--reflets" => {
                    a.reflets = match valeur("--reflets")?.as_str() {
                        "ssr" => true,
                        "aucun" => false,
                        autre => return Err(format!("--reflets : ssr ou aucun, pas {autre}")),
                    }
                }
                "--sondes" => {
                    sondes = Some(match valeur("--sondes")?.as_str() {
                        "oui" => true,
                        "non" => false,
                        autre => return Err(format!("--sondes : oui ou non, pas {autre}")),
                    })
                }
                "--aa" => {
                    a.taa = match valeur("--aa")?.as_str() {
                        "taa" => true,
                        "smaa" => false,
                        autre => return Err(format!("--aa : smaa ou taa, pas {autre}")),
                    }
                }
                "--ssr-max" => a.ssr_max = nombre::<f32>(&valeur("--ssr-max")?)?.clamp(0.0, 0.9),
                "--ssr-pas" => a.ssr_pas = nombre::<u32>(&valeur("--ssr-pas")?)?.clamp(1, 256),
                "--ssr-epaisseur" => {
                    a.ssr_epaisseur = nombre::<f32>(&valeur("--ssr-epaisseur")?)?.clamp(0.01, 10.0)
                }
                "--soleil" => {
                    let v = nombres(&valeur("--soleil")?, 2, "--soleil hauteur,azimut")?;
                    a.soleil = Some(Vec2::new(v[0].clamp(-10.0, 89.0), v[1].rem_euclid(360.0)));
                }
                "--aerosols" => a.aerosols = Some(nombre::<f32>(&valeur("--aerosols")?)?.clamp(0.1, 200.0)),
                "--densite-brume" => {
                    a.densite_brume = nombre::<f32>(&valeur("--densite-brume")?)?.clamp(0.0, 20.0)
                }
                "--pas-brume" => a.pas_brume = nombre::<u32>(&valeur("--pas-brume")?)?.clamp(8, 512),
                "--pose" => {
                    let v = nombres(&valeur("--pose")?, 6, "--pose px,py,pz,vx,vy,vz")?;
                    let borne = |x: f32| x.clamp(-50_000.0, 50_000.0);
                    a.pose = Some((
                        Vec3::new(borne(v[0]), borne(v[1]), borne(v[2])),
                        Vec3::new(borne(v[3]), borne(v[4]), borne(v[5])),
                    ));
                }
                "--viewport" => {
                    let v = nombres(&valeur("--viewport")?, 4, "--viewport x,y,l,h")?;
                    let entier = |x: f32| x.clamp(0.0, 7680.0) as u32;
                    a.viewport = Some(UVec4::new(entier(v[0]), entier(v[1]), entier(v[2]), entier(v[3])));
                }
                "--heure" => {
                    let v = nombre::<f32>(&valeur("--heure")?)?;
                    if !v.is_finite() {
                        return Err(format!("--heure : nombre fini attendu, pas {v}"));
                    }
                    a.heure = Some(v.rem_euclid(24.0));
                }
                "--jour" => a.jour = nombre::<u32>(&valeur("--jour")?)?.min(100_000),
                "--vitesse" => {
                    let v = nombre::<f32>(&valeur("--vitesse")?)?;
                    a.vitesse = if v.is_finite() {
                        v.clamp(0.0, 10_000.0)
                    } else {
                        0.0
                    };
                }
                autre => return Err(format!("option inconnue : {autre}")),
            }
        }
        // Avec `--heure`, pas de sondes par défaut : capturées une seule fois, sans atmosphère et à exposition fixe,
        // elles ne suivent pas l'heure (le soleil sous l'horizon y éclairait les façades en plein).
        a.sondes = sondes.unwrap_or(a.scene == Scene::Ny && !a.avant && a.heure.is_none());
        Ok(a)
    }

    fn nom_scene(&self) -> &'static str {
        match self.scene {
            Scene::S1 => "s1",
            Scene::S2 => "s2",
            Scene::Ny if self.avant => "ny-avant",
            Scene::Ny => "ny",
            Scene::Aube if self.avant => "aube-avant",
            Scene::Aube => "aube",
            Scene::Ville if self.avant => "ville-avant",
            Scene::Ville => "ville",
        }
    }

    /// Exposition fixe : celle donnée, sinon une valeur de nuit par scène (feu de camp plus sombre que la rue).
    fn ev100(&self) -> f32 {
        self.ev100.unwrap_or(match self.scene {
            Scene::S1 => 4.5,
            // Rue éclairée de nuit : EV 4 (avec 5,5, la chaussée sous un lampadaire de 20 lux restait noire).
            Scene::S2 => 4.0,
            Scene::Ny => 4.0,
            // Soleil bas filtré par l'atmosphère : 10 à 30 klx sur les faces éclairées (plein midi : EV 15).
            Scene::Aube | Scene::Ville => 12.0,
        })
    }
}

fn nombre<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("nombre invalide : {s}"))
}

/// `n` nombres finis séparés par des virgules.
fn nombres(s: &str, n: usize, forme: &str) -> Result<Vec<f32>, String> {
    let v: Vec<f32> = s
        .split(',')
        .map(|x| nombre::<f32>(x.trim()))
        .collect::<Result<_, _>>()?;
    if v.len() != n || v.iter().any(|x| !x.is_finite()) {
        return Err(format!("{forme} attendu, pas {s}"));
    }
    Ok(v)
}

/// `x,y` en pixels de l'écran (négatifs permis), bornés à ±32 000 : au-delà, Windows refuse la position.
fn position(s: &str) -> Result<IVec2, String> {
    let (x, y) = s
        .split_once(',')
        .ok_or_else(|| format!("--position : x,y attendu, pas {s}"))?;
    let borne = |v: i32| v.clamp(-32_000, 32_000);
    Ok(IVec2::new(borne(nombre(x.trim())?), borne(nombre(y.trim())?)))
}

/// Tirage stable dans [0, 1) pour un indice (disposition des arbres, des fenêtres…) : même scène à chaque lancement.
fn tirage(i: u32, sel: u32) -> f32 {
    let mut x = (u64::from(i) << 32 | u64::from(sel)).wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// Transition douce de 0 (`x <= bas`) à 1 (`x >= haut`).
fn transition(bas: f32, haut: f32, x: f32) -> f32 {
    let t = ((x - bas) / (haut - bas)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Bruit de valeur lissé dans [0, 1), stable (même tirage que la disposition de la scène). `pas` en mètres.
fn bruit_valeur(x: f32, z: f32, pas: f32, sel: u32) -> f32 {
    let (gx, gz) = (x / pas, z / pas);
    let (ix, iz) = (gx.floor(), gz.floor());
    let coin = |dx: i32, dz: i32| {
        let i = (ix as i32 + dx) as u32;
        let k = (iz as i32 + dz) as u32;
        tirage(i.wrapping_mul(73_856_093) ^ k.wrapping_mul(19_349_663), sel)
    };
    let (sx, sz) = (transition(0.0, 1.0, gx - ix), transition(0.0, 1.0, gz - iz));
    let haut = coin(0, 0) + (coin(1, 0) - coin(0, 0)) * sx;
    let bas = coin(0, 1) + (coin(1, 1) - coin(0, 1)) * sx;
    haut + (bas - haut) * sz
}

/// Rugosité de la chaussée mouillée de `ny` (canal vert = rugosité perceptuelle, bleu = métal nul) : flaques (0,03)
/// dans les caniveaux et les ornières, asphalte mouillé ailleurs (0,16 à 0,28). Environ 4,7 cm par texel. Niveaux de
/// mip calculés ici (sans eux, la rugosité scintille au loin) et filtrage anisotrope (rue vue en rasant).
fn texture_flaques(images: &mut Assets<Image>, largeur: f32, longueur: f32) -> Handle<Image> {
    use bevy::image::{ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    // Texels le long de x (largeur de la chaussée) et le long de z (u = x, v = z dans `Plane3d`).
    const L: usize = 256;
    const H: usize = 4096;
    // Voies de 4 m centrées en −4, 0 et 4 : une ornière à 0,8 m de part et d'autre du centre.
    const ORNIERES: [f32; 6] = [-4.8, -3.2, -0.8, 0.8, 3.2, 4.8];
    let mut niveau = vec![0u8; L * H * 4];
    for j in 0..H {
        let z = (j as f32 + 0.5) / H as f32 * longueur;
        for i in 0..L {
            let x = (i as f32 + 0.5) / L as f32 * largeur - largeur * 0.5;
            // L'eau descend vers les trottoirs (chaussée bombée) et reste dans les ornières.
            let caniveau = transition(largeur * 0.5 - 1.4, largeur * 0.5 - 0.2, x.abs());
            let orniere = ORNIERES
                .iter()
                .map(|o| {
                    let d = (x - o) / 0.35;
                    ops::exp(-d * d)
                })
                .fold(0.0_f32, f32::max);
            let forme = 0.55 * bruit_valeur(x, z, 3.0, 11)
                + 0.30 * bruit_valeur(x, z, 1.2, 12)
                + 0.15 * bruit_valeur(x, z, 0.5, 13);
            let eau = transition(0.62, 0.70, forme + 0.30 * caniveau + 0.12 * orniere);
            let asphalte = 0.16 + 0.12 * bruit_valeur(x, z, 0.8, 14);
            let rugosite = asphalte + (0.03 - asphalte) * eau;
            let p = (j * L + i) * 4;
            niveau[p..p + 4].copy_from_slice(&[0, (rugosite * 255.0).round() as u8, 0, 255]);
        }
    }
    // Niveaux de mip : moyenne 2 × 2, jusqu'à 1 × 1 (13 niveaux, ≈ 5,6 Mo en tout).
    let mut donnees = niveau.clone();
    let (mut l, mut h, mut niveaux) = (L, H, 1u32);
    while l > 1 || h > 1 {
        let (l2, h2) = ((l / 2).max(1), (h / 2).max(1));
        let mut suivant = vec![0u8; l2 * h2 * 4];
        for j in 0..h2 {
            for i in 0..l2 {
                for c in 0..4 {
                    let somme: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)]
                        .iter()
                        .map(|&(di, dj)| {
                            let (si, sj) = ((2 * i + di).min(l - 1), (2 * j + dj).min(h - 1));
                            u32::from(niveau[(sj * l + si) * 4 + c])
                        })
                        .sum();
                    suivant[(j * l2 + i) * 4 + c] = ((somme + 2) / 4) as u8;
                }
            }
        }
        donnees.extend_from_slice(&suivant);
        niveau = suivant;
        (l, h, niveaux) = (l2, h2, niveaux + 1);
    }
    let mut image = Image::new_uninit(
        Extent3d {
            width: L as u32,
            height: H as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        // Linéaire (pas sRGB) : la rugosité est une donnée, pas une couleur.
        TextureFormat::Rgba8Unorm,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = niveaux;
    image.data = Some(donnees);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        anisotropy_clamp: 16,
        ..ImageSamplerDescriptor::linear()
    });
    images.add(image)
}

fn main() -> AppExit {
    let args = match Args::parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return AppExit::error();
        }
    };
    let mut app = App::new();
    if args.hors_ecran {
        // Sans serveur d'affichage : pas de fenêtre, pas de winit, boucle cadencée à 60 Hz.
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: bevy::window::ExitCondition::DontExit,
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>(),
        )
        .add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(
            std::time::Duration::from_secs_f64(1.0 / 60.0),
        ));
    } else {
        app.add_plugins(
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: format!("MCF — ambiance {} ({})", args.nom_scene(), args.nom_tonemap),
                    present_mode: if args.mesure {
                        PresentMode::AutoNoVsync
                    } else {
                        PresentMode::AutoVsync
                    },
                    resolution: WindowResolution::new(args.largeur, args.hauteur)
                        .with_scale_factor_override(1.0),
                    position: args
                        .position
                        .map_or(WindowPosition::Automatic, WindowPosition::At),
                    ..default()
                }),
                ..default()
            }),
        );
    }
    if args.reflets {
        // Bevy 0.20 ne fait les reflets écran (SSR) qu'en rendu différé : tous les matériaux opaques y passent
        // (les transparents, dont la vapeur, restent en rendu direct).
        app.insert_resource(bevy::pbr::DefaultOpaqueRendererMethod::deferred());
    }
    app.add_plugins(McfAmbiancePlugin);
    if args.scene == Scene::Ny && !args.avant {
        app.add_plugins(McfParticulesPlugin)
            .insert_resource(VentParticules(Vec3::new(0.8, 0.0, 0.3)));
    }
    if args.scene == Scene::S2 {
        app.add_plugins((McfMeteoPlugin, McfPrecipitationsPlugin))
            .insert_resource(SourceFond::new(|_, _| 0.0));
        if args.sol_meteo {
            app.add_plugins(McfMateriauMeteoPlugin);
        }
    }
    if args.mesure {
        let mut reglages = BenchSettings::new(&format!("ambiance_{}_{}", args.nom_scene(), args.nom_tonemap))
            .note("scene", args.nom_scene())
            .note("tonemap", &args.nom_tonemap)
            .note("ev100", args.ev100())
            .note("resolution", format!("{}x{}", args.largeur, args.hauteur));
        if let Some(h) = args.heure {
            reglages = reglages.note("heure", h).note("jour", args.jour);
        }
        reglages.warmup_secs = 5.0;
        reglages.duration_secs = args.duree;
        app.add_plugins(BenchPlugin(reglages));
    }
    if let Some(heure) = args.heure {
        app.insert_resource(
            HeureDuMonde {
                jour: args.jour,
                heure,
            }
            .normalisee(),
        )
        .add_systems(Startup, ciel_etoile)
        .add_systems(PostStartup, allumage_de_nuit);
        if args.vitesse > 0.0 {
            app.add_systems(Update, avancer_heure);
        }
    }
    let scene = args.scene;
    let cpu = args.clustering_cpu;
    app.insert_resource(args)
        .add_systems(Startup, camera)
        .add_systems(Update, capture);
    match scene {
        Scene::S1 => app.add_systems(Startup, scene_feu_de_camp),
        Scene::S2 => app.add_systems(Startup, scene_rue_de_nuit),
        Scene::Ny => app.add_systems(Startup, scene_new_york),
        Scene::Aube => app.add_systems(Startup, jour::scene_aube),
        Scene::Ville => app.add_systems(Startup, jour::scene_ville),
    };
    if cpu {
        app.add_systems(Startup, clustering_cpu);
    }
    app.run()
}

/// Pose et visée fixes de chaque scène (yeux d'un piéton).
fn pose(scene: Scene) -> (Vec3, Vec3) {
    match scene {
        Scene::S1 => (Vec3::new(4.2, 1.6, 5.0), Vec3::new(0.0, 0.6, 0.0)),
        Scene::S2 => (Vec3::new(2.0, 1.7, 8.0), Vec3::new(-1.0, 2.5, -60.0)),
        Scene::Ny => (Vec3::new(-2.6, 1.7, 8.0), Vec3::new(1.2, 3.2, -60.0)),
        Scene::Aube | Scene::Ville => jour::pose(scene),
    }
}

/// Parcours lent de la mesure : autour du feu (S1), le long de la rue (S2).
fn parcours(scene: Scene, duree: f32) -> Option<CameraPath> {
    let cle = |t: f32, position: Vec3, look_at: Vec3| CameraKey {
        time: duree * t,
        position,
        look_at,
    };
    let (depart, vise) = pose(scene);
    let cles = match scene {
        Scene::S1 => vec![
            cle(0.0, depart, vise),
            cle(0.33, Vec3::new(-5.5, 1.7, 3.0), vise),
            cle(0.66, Vec3::new(-2.0, 1.5, -6.0), vise),
            cle(1.0, depart, vise),
        ],
        Scene::S2 => vec![
            cle(0.0, depart, vise),
            cle(0.5, Vec3::new(1.0, 1.7, -30.0), Vec3::new(-1.0, 2.5, -100.0)),
            cle(1.0, Vec3::new(-3.0, 1.7, -70.0), Vec3::new(4.0, 3.0, -140.0)),
        ],
        Scene::Ny => vec![
            cle(0.0, depart, vise),
            cle(0.5, Vec3::new(0.0, 1.7, -24.0), Vec3::new(-1.0, 3.0, -90.0)),
            cle(1.0, Vec3::new(2.0, 1.7, -50.0), Vec3::new(-2.0, 3.0, -140.0)),
        ],
        Scene::Aube | Scene::Ville => jour::cles_parcours(scene)
            .into_iter()
            .map(|(t, position, vise)| cle(t, position, vise))
            .collect(),
    };
    CameraPath::new(cles)
}

/// Image cible du rendu hors écran.
#[derive(Resource, Debug, Clone)]
struct CibleHorsEcran(Handle<Image>);

fn camera(mut commandes: Commands, args: Res<Args>, mut images: ResMut<Assets<Image>>) {
    let (position, vise) = args.pose.unwrap_or_else(|| pose(args.scene));
    let cible = args.hors_ecran.then(|| {
        let mut image = Image::new_target_texture(
            args.largeur,
            args.hauteur,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        );
        image.texture_descriptor.usage |= bevy::render::render_resource::TextureUsages::COPY_SRC;
        let cible = images.add(image);
        commandes.insert_resource(CibleHorsEcran(cible.clone()));
        cible
    });
    let mut camera = commandes.spawn((
        Camera3d::default(),
        Transform::from_translation(position).looking_at(vise, Vec3::Y),
        Hdr,
        args.tonemap,
        Bloom::NATURAL,
        Exposure { ev100: args.ev100() },
        Msaa::Sample4,
        // Voit aussi les globes et feux que les sondes de reflet ne capturent pas.
        mcf_ambiance::sondes::couches_camera(),
    ));
    if let Some(cible) = cible {
        camera.insert(bevy::camera::RenderTarget::Image(cible.into()));
    }
    if let Some(v) = args.viewport {
        // Rectangle borné à la fenêtre (au moins 1 pixel) : la caméra ne dessine que là, comme la vue 3D de
        // l'éditeur entre ses panneaux.
        let x = v.x.min(args.largeur - 1);
        let y = v.y.min(args.hauteur - 1);
        camera.insert(Camera {
            viewport: Some(bevy::camera::Viewport {
                physical_position: UVec2::new(x, y),
                physical_size: UVec2::new(v.z.clamp(1, args.largeur - x), v.w.clamp(1, args.hauteur - y)),
                ..default()
            }),
            ..default()
        });
    }
    if args.heure.is_some() && args.ev100.is_none() {
        // L'exposition suit la hauteur du soleil (`--ev` la fixe). Hors de la ville, la nuit reste lisible ; `ny`
        // a ses rues éclairées et sa propre lumière ambiante.
        if args.scene == Scene::Ny {
            camera.insert(ExpositionDuCycle);
        } else {
            camera.insert(NuitLisibleDuCycle);
        }
    }
    if args.reflets {
        // Rendu différé = pas de MSAA : SMAA par défaut (TAA écarté d'abord : traînées sur les néons qui clignotent
        // et sur la vapeur). `--aa taa` : essai du lissage du grain du SSR.
        if args.taa {
            camera.insert(bevy::anti_alias::taa::TemporalAntiAliasing::default());
        } else {
            camera.insert(bevy::anti_alias::smaa::Smaa::default());
        }
        camera.insert((
            Msaa::Off,
            bevy::pbr::ScreenSpaceReflections {
                // Piège : par défaut, Bevy coupe le SSR sous une rugosité de 0,08, donc sur les flaques (0,03).
                min_perceptual_roughness: 0.0..0.0,
                // Chaussée 0,12 à 0,30 : reflets pleins ; trottoir (0,55) : taches floues de la lumière directe
                // seulement (un reflet écran flou y coûterait sans se voir).
                max_perceptual_roughness: args.ssr_max..args.ssr_max + 0.10,
                // Rue longue et rasante : plus de pas que par défaut (10) pour ne pas rater les enseignes.
                linear_steps: args.ssr_pas,
                thickness: args.ssr_epaisseur,
                // Bords de l'écran : fondu au lieu d'une coupure nette du reflet.
                edge_fadeout: 0.0..0.06,
                ..default()
            },
        ));
    }
    match args.scene {
        Scene::S1 => {
            camera.insert(DistanceFog {
                color: Color::srgb(0.010, 0.013, 0.025),
                falloff: FogFalloff::Exponential { density: 0.012 },
                ..default()
            });
        }
        Scene::S2 => {
            camera.insert((
                // Piège Bevy : la couleur du brouillard se mélange APRÈS l'exposition (valeur d'affichage, pas physique).
                // À 0,03, le brouillard était plus clair que la chaussée sous un lampadaire et noyait les flaques.
                DistanceFog {
                    color: Color::srgb(0.005, 0.0055, 0.007),
                    falloff: FogFalloff::Exponential { density: 0.018 },
                    ..default()
                },
                EclaboussuresPluie,
            ));
        }
        Scene::Ny if args.heure.is_some() => {
            jour::camera_rue_du_cycle(&mut camera);
            camera.insert(bevy::core_pipeline::prepass::DepthPrepass);
        }
        Scene::Ny => {
            camera.insert((
                DistanceFog {
                    color: Color::srgb(0.004, 0.0045, 0.006),
                    // 0,012 noyait la rue dès 60 m (51 %) : 0,007 garde la profondeur sans voile.
                    falloff: FogFalloff::Exponential { density: 0.007 },
                    ..default()
                },
                // Particules douces : la vapeur s'efface contre la chaussée au lieu de la couper net.
                bevy::core_pipeline::prepass::DepthPrepass,
            ));
        }
        // Brume : perspective aérienne de l'atmosphère et nappes volumétriques, pas de `DistanceFog`.
        Scene::Aube | Scene::Ville => jour::camera_jour(&mut camera, &args),
    }
    if args.mesure {
        match parcours(args.scene, args.duree) {
            Some(chemin) => {
                camera.insert(BenchCamera(chemin));
            }
            None => error!("parcours caméra invalide"),
        }
    }
}

/// S1 : feu de camp, campagne, nuit claire.
fn scene_feu_de_camp(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
) {
    commandes.insert_resource(ClearColor(Color::srgb(0.004, 0.006, 0.016)));
    // Ciel de nuit seulement : la valeur par défaut de Bevy (80 cd/m², plein jour) éclairait toute la scène.
    commandes.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.55, 0.65, 1.0),
        brightness: 0.4,
        ..default()
    });
    // Pleine lune « de jeu » : 3 lux (la vraie fait ≈ 0,25 lux, illisible à l'écran), froide, ombres longues.
    commandes.spawn((
        Name::new("Lune"),
        DirectionalLight {
            illuminance: 3.0,
            color: Color::srgb(0.72, 0.80, 1.0),
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-0.5, 0.8, -0.4).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commandes.spawn((
        Name::new("Prairie"),
        Mesh3d(maillages.add(Plane3d::default().mesh().size(240.0, 240.0))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::srgb(0.09, 0.12, 0.06),
            perceptual_roughness: 0.95,
            ..default()
        })),
    ));
    // Foyer : cercle de pierres, bûches croisées.
    let pierre = maillages.add(Sphere::new(0.13));
    let mat_pierre = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.31, 0.29),
        perceptual_roughness: 0.9,
        ..default()
    });
    for i in 0..11 {
        let angle = i as f32 / 11.0 * core::f32::consts::TAU;
        commandes.spawn((
            Mesh3d(pierre.clone()),
            MeshMaterial3d(mat_pierre.clone()),
            Transform::from_xyz(0.62 * ops::cos(angle), 0.06, 0.62 * ops::sin(angle)).with_scale(Vec3::new(
                1.0 + 0.4 * tirage(i, 1),
                0.6,
                1.0 + 0.3 * tirage(i, 2),
            )),
        ));
    }
    let buche = maillages.add(Cylinder::new(0.06, 0.95));
    let mat_buche = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.18, 0.11, 0.06),
        perceptual_roughness: 0.85,
        ..default()
    });
    for i in 0..4 {
        let lacet = i as f32 * core::f32::consts::FRAC_PI_4;
        commandes.spawn((
            Mesh3d(buche.clone()),
            MeshMaterial3d(mat_buche.clone()),
            Transform::from_xyz(0.0, 0.12, 0.0)
                .with_rotation(Quat::from_rotation_y(lacet) * Quat::from_rotation_z(1.25)),
        ));
    }
    // Flamme provisoire : bloc émissif (les vraies flammes viennent à l'étape A3). Aucune ombre portée par elle.
    commandes.spawn((
        Name::new("Flamme (bloc)"),
        Mesh3d(maillages.add(Cone {
            radius: 0.24,
            height: 0.7,
        })),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(1.0, 0.45, 0.12) * 2500.0,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.45, 0.0),
        bevy::light::NotShadowCaster,
    ));
    commandes.spawn((
        Name::new("Lumière du feu"),
        PointLight {
            intensity: 8_000.0,
            range: 35.0,
            radius: 0.25,
            shadow_maps_enabled: true,
            ..default()
        },
        LumiereVacillante {
            graine: 1,
            ..default()
        },
        Transform::from_xyz(0.0, 0.55, 0.0),
    ));
    // Personnages en blocs autour du feu (deux debout, un assis sur une bûche).
    let corps = maillages.add(Capsule3d::new(0.24, 1.2));
    let tenues = [
        Color::srgb(0.20, 0.22, 0.30),
        Color::srgb(0.35, 0.18, 0.12),
        Color::srgb(0.25, 0.28, 0.18),
    ];
    for (i, (angle, hauteur, echelle)) in [(0.6_f32, 0.84, 1.0), (2.4, 0.84, 1.0), (4.1, 0.55, 0.75)]
        .into_iter()
        .enumerate()
    {
        commandes.spawn((
            Name::new(format!("Personnage {i}")),
            Mesh3d(corps.clone()),
            MeshMaterial3d(materiaux.add(StandardMaterial {
                base_color: tenues[i],
                perceptual_roughness: 0.8,
                ..default()
            })),
            Transform::from_xyz(2.1 * ops::cos(angle), hauteur, 2.1 * ops::sin(angle))
                .with_scale(Vec3::new(1.0, echelle, 1.0)),
        ));
    }
    // Arbres en blocs (tronc + houppier), disposition stable.
    let tronc = maillages.add(Cylinder::new(0.16, 3.0));
    let houppier = maillages.add(Cone {
        radius: 1.4,
        height: 3.8,
    });
    let mat_tronc = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.11, 0.07),
        perceptual_roughness: 0.9,
        ..default()
    });
    let mat_feuilles = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.06, 0.12, 0.05),
        perceptual_roughness: 0.85,
        ..default()
    });
    for i in 0..18 {
        let angle = tirage(i, 3) * core::f32::consts::TAU;
        let distance = 7.0 + 12.0 * tirage(i, 4);
        let (x, z) = (distance * ops::cos(angle), distance * ops::sin(angle));
        let taille = 0.8 + 0.5 * tirage(i, 5);
        commandes
            .spawn((
                Name::new(format!("Arbre {i}")),
                Transform::from_xyz(x, 0.0, z).with_scale(Vec3::splat(taille)),
                Visibility::default(),
            ))
            .with_children(|arbre| {
                arbre.spawn((
                    Mesh3d(tronc.clone()),
                    MeshMaterial3d(mat_tronc.clone()),
                    Transform::from_xyz(0.0, 1.5, 0.0),
                ));
                arbre.spawn((
                    Mesh3d(houppier.clone()),
                    MeshMaterial3d(mat_feuilles.clone()),
                    Transform::from_xyz(0.0, 4.3, 0.0),
                ));
            });
    }
}

/// S2 : rue de ville, nuit, pluie.
fn scene_rue_de_nuit(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut meteo: MessageWriter<ChangerMeteo>,
    args: Res<Args>,
    // Présents seulement avec `--sol-meteo` (plugin du matériau météo).
    materiaux_meteo: Option<ResMut<Assets<MateriauMeteo>>>,
    carte_abris: Option<Res<CarteAbris>>,
) {
    commandes.insert_resource(ClearColor(Color::srgb(0.012, 0.013, 0.020)));
    // Halo de la ville sous les nuages (pas la valeur de jour de Bevy) : faible, un peu orangé.
    commandes.insert_resource(GlobalAmbientLight {
        color: Color::srgb(1.0, 0.85, 0.7),
        brightness: 1.0,
        ..default()
    });
    meteo.write(ChangerMeteo {
        cible: PresetMeteo::Pluie.etat(),
        duree_s: 0.0,
    });
    // Ciel couvert de nuit : presque rien, le reste vient de la ville.
    commandes.spawn((
        DirectionalLight {
            illuminance: 0.05,
            color: Color::srgb(0.7, 0.75, 0.9),
            ..default()
        },
        Transform::from_xyz(0.3, 1.0, 0.2).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    const LONGUEUR: f32 = 220.0;
    const DEMI_CHAUSSEE: f32 = 6.0;
    const TROTTOIR: f32 = 3.0;
    // Chaussée lisse (mouillée à l'œil, sans vrais reflets : étape A4) et trottoirs.
    let chaussee = commandes
        .spawn((
            Name::new("Chaussée"),
            Mesh3d(maillages.add(Plane3d::default().mesh().size(2.0 * DEMI_CHAUSSEE, LONGUEUR))),
            Transform::from_xyz(0.0, 0.0, -LONGUEUR * 0.5 + 20.0),
        ))
        .id();
    match (materiaux_meteo, carte_abris) {
        (Some(mut materiaux_meteo), Some(carte)) if args.sol_meteo => {
            // `--sol-meteo` : asphalte SEC (le matériau du jeu le mouille selon la pluie : albédo plus sombre, film
            // d'eau lisse, flaques dans les creux du bruit, ondes des impacts de pluie près de la caméra). Asphalte
            // ≈ 8 % de réflexion diffuse à sec (sRGB 0,30), porosité moyenne.
            let base = StandardMaterial {
                base_color: Color::srgb(0.30, 0.30, 0.31),
                perceptual_roughness: 0.85,
                ..default()
            };
            commandes.entity(chaussee).insert(MeshMaterial3d(
                materiaux_meteo.add(materiau_meteo(base, 0.5, 1.0, &carte)),
            ));
        }
        _ => {
            commandes
                .entity(chaussee)
                .insert(MeshMaterial3d(materiaux.add(StandardMaterial {
                    // Asphalte mouillé : ≈ 5 % de réflexion diffuse (sRGB 0,22). L'ancien 0,045 sRGB (0,35 % en
                    // linéaire) rendait la chaussée noire sous les lampadaires.
                    base_color: Color::srgb(0.22, 0.22, 0.23),
                    perceptual_roughness: 0.18,
                    ..default()
                })));
        }
    }
    let trottoir = maillages.add(Cuboid::new(TROTTOIR, 0.15, LONGUEUR));
    let mat_trottoir = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.20, 0.20, 0.21),
        perceptual_roughness: 0.35,
        ..default()
    });
    for cote in [-1.0_f32, 1.0] {
        commandes.spawn((
            Mesh3d(trottoir.clone()),
            MeshMaterial3d(mat_trottoir.clone()),
            Transform::from_xyz(
                cote * (DEMI_CHAUSSEE + TROTTOIR * 0.5),
                0.075,
                -LONGUEUR * 0.5 + 20.0,
            ),
        ));
    }
    // Bâtiments et fenêtres : 3 matériaux de fenêtre partagés (chaude, froide, éteinte).
    let fenetre = maillages.add(Rectangle::new(1.3, 1.7));
    let fen_chaude = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(1.0, 0.72, 0.42) * 60.0,
        ..default()
    });
    let fen_froide = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(0.75, 0.85, 1.0) * 45.0,
        ..default()
    });
    let fen_eteinte = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.025, 0.03),
        perceptual_roughness: 0.05,
        ..default()
    });
    let facade_x = DEMI_CHAUSSEE + TROTTOIR;
    let mut fenetres = 0u32;
    for (n, cote) in [-1.0_f32, 1.0].into_iter().enumerate() {
        let mut z = 15.0;
        let mut i = n as u32 * 100;
        while z > -LONGUEUR + 20.0 {
            let largeur = 12.0 + 8.0 * tirage(i, 10);
            let hauteur = 10.0 + 22.0 * tirage(i, 11);
            let gris = 0.18 + 0.15 * tirage(i, 12);
            let centre_z = z - largeur * 0.5;
            commandes.spawn((
                Name::new(format!("Bâtiment {i}")),
                Mesh3d(maillages.add(Cuboid::new(12.0, hauteur, largeur - 0.4))),
                MeshMaterial3d(materiaux.add(StandardMaterial {
                    base_color: Color::srgb(gris, gris * 0.97, gris * 0.93),
                    perceptual_roughness: 0.8,
                    ..default()
                })),
                Transform::from_xyz(cote * (facade_x + 6.0), hauteur * 0.5, centre_z),
            ));
            // Fenêtres sur la façade côté rue ; une sur deux à peu près est allumée, choix stable par bâtiment.
            let etages = ((hauteur - 3.0) / 3.2) as u32;
            let colonnes = ((largeur - 2.0) / 2.6) as u32;
            let part_allumee = 0.25 + 0.45 * tirage(i, 13);
            for e in 0..etages {
                for c in 0..colonnes {
                    let k = e * 64 + c;
                    let t = tirage(i * 4096 + k, 14);
                    let mat = if t < part_allumee * 0.75 {
                        fen_chaude.clone()
                    } else if t < part_allumee {
                        fen_froide.clone()
                    } else {
                        fen_eteinte.clone()
                    };
                    let fz = z - 1.0 - 1.3 - c as f32 * 2.6;
                    let fy = 3.6 + e as f32 * 3.2;
                    commandes.spawn((
                        Mesh3d(fenetre.clone()),
                        MeshMaterial3d(mat),
                        Transform::from_xyz(cote * (facade_x - 0.02), fy, fz)
                            .with_rotation(Quat::from_rotation_y(-cote * core::f32::consts::FRAC_PI_2)),
                        bevy::light::NotShadowCaster,
                    ));
                    fenetres += 1;
                }
            }
            z -= largeur;
            i += 1;
        }
    }
    // Lampadaires : tous les 25 m, en quinconce. Ombres sur les 4 plus proches de la caméra seulement (budget).
    let mat_poteau = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.12, 0.12, 0.13),
        metallic: 0.6,
        perceptual_roughness: 0.4,
        ..default()
    });
    let mat_lanterne = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(1.0, 0.86, 0.66) * 4000.0,
        ..default()
    });
    let poteau = maillages.add(Cylinder::new(0.08, 7.0));
    let lanterne = maillages.add(Cuboid::new(0.6, 0.12, 0.3));
    let camera_z = pose(Scene::S2).0.z;
    let mut lampadaires: Vec<(f32, f32)> = Vec::new();
    for k in 0..9 {
        for (j, cote) in [-1.0_f32, 1.0].into_iter().enumerate() {
            let z = 10.0 - k as f32 * 25.0 - j as f32 * 12.5;
            lampadaires.push((cote * (DEMI_CHAUSSEE + 0.6), z));
        }
    }
    let mut par_distance: Vec<usize> = (0..lampadaires.len()).collect();
    par_distance.sort_by(|a, b| {
        (lampadaires[*a].1 - camera_z)
            .abs()
            .total_cmp(&(lampadaires[*b].1 - camera_z).abs())
    });
    for (rang, &idx) in par_distance.iter().enumerate() {
        let (x, z) = lampadaires[idx];
        let vers_route = -x.signum();
        commandes.spawn((
            Mesh3d(poteau.clone()),
            MeshMaterial3d(mat_poteau.clone()),
            Transform::from_xyz(x, 3.5, z),
        ));
        commandes.spawn((
            Mesh3d(lanterne.clone()),
            MeshMaterial3d(mat_lanterne.clone()),
            Transform::from_xyz(x + vers_route * 0.9, 6.95, z),
            bevy::light::NotShadowCaster,
        ));
        let position = Vec3::new(x + vers_route * 0.9, 6.85, z);
        if args.lampes_ponctuelles {
            commandes.spawn((
                Name::new(format!("Lampadaire {idx}")),
                PointLight {
                    intensity: 12_000.0,
                    range: 32.0,
                    radius: 0.2,
                    color: Color::srgb(1.0, 0.85, 0.66),
                    shadow_maps_enabled: rang < 4,
                    ..default()
                },
                Transform::from_translation(position),
            ));
            continue;
        }
        commandes.spawn((
            Name::new(format!("Lampadaire {idx}")),
            SpotLight {
                intensity: lumens_spot(12_000.0, 1.0),
                range: 32.0,
                radius: 0.2,
                color: Color::srgb(1.0, 0.85, 0.66),
                outer_angle: 1.0,
                inner_angle: 0.35,
                shadow_maps_enabled: rang < 4,
                ..default()
            },
            Transform::from_translation(position)
                .looking_at(Vec3::new(x + vers_route * 3.0, 0.0, z), Vec3::X),
        ));
    }
    // Enseigne au néon sur une façade, avec sa lumière colorée.
    commandes.spawn((
        Name::new("Enseigne"),
        Mesh3d(maillages.add(Cuboid::new(0.15, 0.8, 4.0))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(1.0, 0.15, 0.6) * 900.0,
            ..default()
        })),
        Transform::from_xyz(-(facade_x - 0.1), 4.2, -18.0),
        bevy::light::NotShadowCaster,
    ));
    commandes.spawn((
        PointLight {
            intensity: 1_500.0,
            range: 14.0,
            color: Color::srgb(1.0, 0.25, 0.65),
            ..default()
        },
        Transform::from_xyz(-(facade_x - 0.8), 4.2, -18.0),
    ));
    // Voiture garée, phares allumés vers la caméra.
    let voiture = Vec3::new(3.6, 0.0, -24.0);
    commandes.spawn((
        Name::new("Voiture (bloc)"),
        Mesh3d(maillages.add(Cuboid::new(1.8, 1.4, 4.5))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::srgb(0.30, 0.04, 0.05),
            metallic: 0.8,
            perceptual_roughness: 0.25,
            ..default()
        })),
        Transform::from_translation(voiture + Vec3::Y * 0.75),
    ));
    let phare = maillages.add(Cuboid::new(0.35, 0.15, 0.05));
    let mat_phare = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(1.0, 0.97, 0.92) * 6000.0,
        ..default()
    });
    for cote in [-1.0_f32, 1.0] {
        let p = voiture + Vec3::new(cote * 0.6, 0.75, 2.27);
        commandes.spawn((
            Mesh3d(phare.clone()),
            MeshMaterial3d(mat_phare.clone()),
            Transform::from_translation(p),
            bevy::light::NotShadowCaster,
        ));
        commandes.spawn((
            SpotLight {
                intensity: lumens_spot(1_500.0, 0.45),
                range: 45.0,
                color: Color::srgb(1.0, 0.97, 0.92),
                outer_angle: 0.45,
                inner_angle: 0.2,
                ..default()
            },
            Transform::from_translation(p + Vec3::Z * 0.05)
                .looking_at(p + Vec3::new(0.0, -0.6, 20.0), Vec3::Y),
        ));
    }
    info!(
        "S2 : {} lampadaires (4 avec ombre), {fenetres} fenêtres",
        lampadaires.len()
    );
}

/// Matériaux d'un tube de néon : allumé (émissif) et éteint (verre sombre).
fn materiaux_tube(
    materiaux: &mut Assets<StandardMaterial>,
    couleur: LinearRgba,
    force: f32,
) -> (Handle<StandardMaterial>, Handle<StandardMaterial>) {
    let allume = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: couleur * force,
        ..default()
    });
    let eteint = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.07, 0.06, 0.07),
        perceptual_roughness: 0.25,
        ..default()
    });
    (allume, eteint)
}

/// Une enseigne au néon : une lumière ponctuelle et ses tubes (position, taille, motif propre).
struct Enseigne {
    nom: &'static str,
    lumiere: Vec3,
    couleur: LinearRgba,
    lumens: f32,
    portee: f32,
    motif: Motif,
    graine: u32,
    tubes: Vec<(Vec3, Vec3, Motif)>,
}

/// Pose une enseigne. `avant` : lumière fixe et tubes fixes (moyens d'avant l'étape 1).
fn poser_enseigne(
    commandes: &mut Commands,
    maillages: &mut Assets<Mesh>,
    materiaux: &mut Assets<StandardMaterial>,
    e: Enseigne,
    avant: bool,
) {
    let couleur = Color::LinearRgba(e.couleur);
    let mut lumiere = commandes.spawn((
        Name::new(e.nom),
        PointLight {
            intensity: e.lumens,
            range: e.portee,
            radius: 0.3,
            color: couleur,
            ..default()
        },
        Transform::from_translation(e.lumiere),
    ));
    if !avant {
        lumiere.insert(
            LumiereLocale::new(e.lumens)
                .motif(e.motif, e.graine)
                .fondu(60.0, 90.0),
        );
    }
    let id = lumiere.id();
    let (allume, eteint) = materiaux_tube(materiaux, e.couleur, 700.0);
    for (k, (position, taille, motif)) in e.tubes.into_iter().enumerate() {
        let mut tube = commandes.spawn((
            Mesh3d(maillages.add(Cuboid::from_size(taille))),
            MeshMaterial3d(allume.clone()),
            Transform::from_translation(position),
            bevy::light::NotShadowCaster,
        ));
        if !avant {
            tube.insert(TubeLumineux {
                lumiere: id,
                allume: allume.clone(),
                eteint: eteint.clone(),
                motif,
                graine: e.graine * 31 + k as u32,
            });
        }
    }
}

/// Scène de référence de C-2026-12-11-LUMIERE : rue de New York la nuit, après la pluie.
fn scene_new_york(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut milieux: ResMut<Assets<bevy::light::atmosphere::ScatteringMedium>>,
    args: Res<Args>,
) {
    let avant = args.avant;
    commandes.insert_resource(ClearColor(Color::srgb(0.006, 0.007, 0.013)));
    // Halo de la ville sous un ciel bas : faible, orangé (le défaut de Bevy, 80 cd/m², éclaire comme le jour).
    // À 0,8, toutes les façades sortaient en brun gris uniforme (image laiteuse) : les lampadaires doivent dominer.
    commandes.insert_resource(GlobalAmbientLight {
        color: Color::srgb(1.0, 0.82, 0.65),
        brightness: 0.2,
        ..default()
    });
    if args.heure.is_some() {
        // `--heure` : ciel physique, soleil et lune du cycle (de jour, la rue est éclairée par le soleil).
        jour::ciel_de_rue(&mut commandes, &mut milieux);
    } else {
        commandes.spawn((
            DirectionalLight {
                illuminance: 0.05,
                color: Color::srgb(0.7, 0.75, 0.9),
                ..default()
            },
            Transform::from_xyz(0.3, 1.0, 0.2).looking_at(Vec3::ZERO, Vec3::Y),
        ));
    }
    const LONGUEUR: f32 = 200.0;
    const DEMI_CHAUSSEE: f32 = 6.0;
    const TROTTOIR: f32 = 4.0;
    // Carrefour : pas de bâtiment entre ces deux z (rue transversale).
    const CARREFOUR: [f32; 2] = [-70.0, -56.0];
    let centre_z = -LONGUEUR * 0.5 + 20.0;
    // Chaussée mouillée : asphalte ≈ 5 % (sRGB 0,22), très lisse (les lumières s'y reflètent en traînées).
    // Étape 4 (sans `--avant`) : rugosité lue dans une texture de flaques (caniveaux, ornières), 0,03 à 0,28.
    let flaques = (!args.avant).then(|| texture_flaques(&mut images, 2.0 * DEMI_CHAUSSEE, LONGUEUR));
    commandes.spawn((
        Name::new("Chaussée"),
        Mesh3d(maillages.add(Plane3d::default().mesh().size(2.0 * DEMI_CHAUSSEE, LONGUEUR))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::srgb(0.20, 0.20, 0.21),
            // Avec la texture, la rugosité est celle du canal vert (facteur 1).
            perceptual_roughness: if flaques.is_some() { 1.0 } else { 0.12 },
            metallic_roughness_texture: flaques,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.0, centre_z),
    ));
    let trottoir = maillages.add(Cuboid::new(TROTTOIR, 0.15, LONGUEUR));
    // Trottoir à peine humide (rugosité 0,55) : plus lisse, il reflète les lumières de vitrine en taches rondes.
    let mat_trottoir = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.30, 0.30, 0.31),
        perceptual_roughness: 0.55,
        ..default()
    });
    for cote in [-1.0_f32, 1.0] {
        commandes.spawn((
            Mesh3d(trottoir.clone()),
            MeshMaterial3d(mat_trottoir.clone()),
            Transform::from_xyz(cote * (DEMI_CHAUSSEE + TROTTOIR * 0.5), 0.075, centre_z),
        ));
    }
    // Marquages : lignes blanches discontinues (voies), passage piéton avant le carrefour.
    let mat_peinture = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.75, 0.75, 0.72),
        perceptual_roughness: 0.35,
        ..default()
    });
    let tiret = maillages.add(Cuboid::new(0.15, 0.01, 3.0));
    for x in [-2.0_f32, 2.0] {
        let mut z = 15.0;
        while z > -LONGUEUR + 20.0 {
            if !(CARREFOUR[0]..=CARREFOUR[1] + 4.0).contains(&z) {
                commandes.spawn((
                    Mesh3d(tiret.clone()),
                    MeshMaterial3d(mat_peinture.clone()),
                    Transform::from_xyz(x, 0.005, z),
                ));
            }
            z -= 9.0;
        }
    }
    let bande = maillages.add(Cuboid::new(0.6, 0.01, 3.0));
    for k in 0..10 {
        commandes.spawn((
            Mesh3d(bande.clone()),
            MeshMaterial3d(mat_peinture.clone()),
            Transform::from_xyz(-5.4 + k as f32 * 1.2, 0.005, CARREFOUR[1] + 2.5),
        ));
    }
    // Plaque d'égout (fonte) et cheminée de chantier rayée orange et blanc.
    let plaque = Vec3::new(0.8, 0.0, -4.0);
    commandes.spawn((
        Name::new("Plaque d'égout"),
        Mesh3d(maillages.add(Cylinder::new(0.38, 0.03))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::srgb(0.10, 0.10, 0.10),
            metallic: 0.9,
            perceptual_roughness: 0.45,
            ..default()
        })),
        Transform::from_translation(plaque),
    ));
    let cheminee = Vec3::new(3.4, 0.0, -14.0);
    let mat_orange = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.35, 0.05),
        perceptual_roughness: 0.5,
        ..default()
    });
    let mat_blanc = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.85, 0.82),
        perceptual_roughness: 0.5,
        ..default()
    });
    let anneau = maillages.add(Cylinder::new(0.28, 0.4));
    for k in 0..4 {
        commandes.spawn((
            Mesh3d(anneau.clone()),
            MeshMaterial3d(if k % 2 == 0 {
                mat_orange.clone()
            } else {
                mat_blanc.clone()
            }),
            Transform::from_translation(cheminee + Vec3::Y * (0.2 + 0.4 * k as f32)),
        ));
    }
    if !avant {
        commandes.spawn((
            Name::new("Vapeur (plaque)"),
            EmetteurParticules::new(Prereglage::vapeur(), 14.0)
                .vitesse(Vec3::new(0.0, 0.9, 0.0))
                .rayon(0.3),
            Transform::from_translation(plaque + Vec3::Y * 0.05),
        ));
        commandes.spawn((
            Name::new("Vapeur (cheminée)"),
            EmetteurParticules::new(Prereglage::vapeur(), 45.0)
                .vitesse(Vec3::new(0.0, 2.2, 0.0))
                .rayon(0.2),
            Transform::from_translation(cheminee + Vec3::Y * 1.65),
        ));
    }
    // Bâtiments : brique ou pierre, vitrines au rez-de-chaussée, fenêtres aux étages, escaliers de secours.
    let fenetre = maillages.add(Rectangle::new(1.2, 1.7));
    // Fenêtres allumées : 8 à 24 cd/m² (pièce éclairée vue de la rue), exposées par la caméra.
    // Piège Bevy : `emissive_exposure_weight` vaut 0 par défaut, l'émissif est alors une valeur d'AFFICHAGE (50 =
    // blanc saturé à toute exposition, et un bloom qui voilait toute l'image). Avec 1, il est en cd/m² comme les
    // lumières : à EV 4 (exposition 1 / 19,2), 24 cd/m² donnent 1,25. Trois niveaux chauds cassent la grille.
    let fen_chaudes = [8.0_f32, 14.0, 24.0].map(|force| {
        materiaux.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(1.0, 0.72, 0.42) * force,
            emissive_exposure_weight: 1.0,
            ..default()
        })
    });
    let fen_froide = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(0.75, 0.85, 1.0) * 12.0,
        emissive_exposure_weight: 1.0,
        ..default()
    });
    let fen_eteinte = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.025, 0.03),
        perceptual_roughness: 0.05,
        ..default()
    });
    let vitrine = maillages.add(Rectangle::new(3.2, 2.4));
    let mat_vitrine = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(1.0, 0.80, 0.55) * 22.0,
        emissive_exposure_weight: 1.0,
        ..default()
    });
    let palier = maillages.add(Cuboid::new(1.1, 0.06, 3.0));
    let garde_corps = maillages.add(Cuboid::new(0.04, 0.9, 3.0));
    let mat_fer = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.05, 0.05),
        metallic: 0.7,
        perceptual_roughness: 0.6,
        ..default()
    });
    let facade_x = DEMI_CHAUSSEE + TROTTOIR;
    let mut vitrines_eclairees = 0;
    for (n, cote) in [-1.0_f32, 1.0].into_iter().enumerate() {
        let mut z = 15.0;
        let mut i = n as u32 * 100;
        while z > -LONGUEUR + 20.0 {
            let largeur = 10.0 + 8.0 * tirage(i, 20);
            if z - largeur < CARREFOUR[1] && z > CARREFOUR[0] {
                z = CARREFOUR[0];
                i += 1;
                continue;
            }
            let hauteur = 14.0 + 30.0 * tirage(i, 21);
            let brique = tirage(i, 22) < 0.65;
            let couleur = if brique {
                Color::srgb(0.30 + 0.08 * tirage(i, 23), 0.15 + 0.04 * tirage(i, 24), 0.11)
            } else {
                let g = 0.32 + 0.12 * tirage(i, 23);
                Color::srgb(g, g * 0.95, g * 0.86)
            };
            let milieu_z = z - largeur * 0.5;
            commandes.spawn((
                Name::new(format!("Immeuble {i}")),
                Mesh3d(maillages.add(Cuboid::new(14.0, hauteur, largeur - 0.3))),
                MeshMaterial3d(materiaux.add(StandardMaterial {
                    base_color: couleur,
                    perceptual_roughness: 0.85,
                    ..default()
                })),
                Transform::from_xyz(cote * (facade_x + 7.0), hauteur * 0.5, milieu_z),
            ));
            let face = Quat::from_rotation_y(-cote * core::f32::consts::FRAC_PI_2);
            // Vitrine éclairée (une sur trois éteinte), avec une lumière sur le trottoir pour les 8 plus proches.
            if tirage(i, 25) < 0.7 {
                let p = Vec3::new(cote * (facade_x - 0.02), 1.5, milieu_z);
                commandes.spawn((
                    Mesh3d(vitrine.clone()),
                    MeshMaterial3d(mat_vitrine.clone()),
                    Transform::from_translation(p).with_rotation(face),
                    bevy::light::NotShadowCaster,
                ));
                if vitrines_eclairees < 8 {
                    vitrines_eclairees += 1;
                    // Lumière DANS la boutique (0,3 m derrière la vitre, en haut de la vitrine), petite sphère.
                    // Avant : sphère de 0,5 m à 0,8 m devant la vitre ; la chaussée mouillée (rugosité 0,12)
                    // reflétait cette sphère invisible en un disque net, sans lien avec la vitrine. Ici, le reflet
                    // tombe là où tomberait celui de la vitrine, et il est petit. La façade n'est pas éclairée
                    // (lumière derrière son plan) ; sans ombres, la lumière traverse le bloc de l'immeuble.
                    let mut l = commandes.spawn((
                        PointLight {
                            intensity: 900.0,
                            range: 9.0,
                            radius: 0.12,
                            color: Color::srgb(1.0, 0.80, 0.58),
                            ..default()
                        },
                        Transform::from_translation(p + Vec3::new(cote * 0.3, 0.8, 0.0)),
                    ));
                    if !avant {
                        l.insert(LumiereLocale::new(900.0).fondu(45.0, 70.0));
                    }
                }
            }
            // Fenêtres des étages.
            let etages = ((hauteur - 5.0) / 3.3) as u32;
            let colonnes = ((largeur - 2.0) / 2.4) as u32;
            let part_allumee = 0.2 + 0.4 * tirage(i, 26);
            for e in 0..etages {
                for c in 0..colonnes {
                    let t = tirage(i * 4096 + e * 64 + c, 27);
                    let mat = if t < part_allumee * 0.75 {
                        fen_chaudes[(tirage(i * 4096 + e * 64 + c, 29) * 3.0) as usize % 3].clone()
                    } else if t < part_allumee {
                        fen_froide.clone()
                    } else {
                        fen_eteinte.clone()
                    };
                    commandes.spawn((
                        Mesh3d(fenetre.clone()),
                        MeshMaterial3d(mat),
                        Transform::from_xyz(
                            cote * (facade_x - 0.02),
                            5.2 + e as f32 * 3.3,
                            z - 1.0 - 1.2 - c as f32 * 2.4,
                        )
                        .with_rotation(face),
                        bevy::light::NotShadowCaster,
                    ));
                }
            }
            // Escalier de secours (paliers + garde-corps) sur une façade de brique sur deux.
            if brique && tirage(i, 28) < 0.5 {
                for e in 1..etages.min(7) {
                    let y = 4.4 + e as f32 * 3.3;
                    commandes.spawn((
                        Mesh3d(palier.clone()),
                        MeshMaterial3d(mat_fer.clone()),
                        Transform::from_xyz(cote * (facade_x - 0.55), y, milieu_z),
                    ));
                    commandes.spawn((
                        Mesh3d(garde_corps.clone()),
                        MeshMaterial3d(mat_fer.clone()),
                        Transform::from_xyz(cote * (facade_x - 1.08), y + 0.45, milieu_z),
                    ));
                }
            }
            z -= largeur;
            i += 1;
        }
    }
    // Lampadaires : spots tous les 30 m, en quinconce. Avant : ombres fixes sur les 4 plus proches. Après : budget
    // d'ombres (4 plus proches de la caméra, suivies) et fondu au loin (la lanterne émissive reste, le bloom fait le
    // halo).
    let mat_poteau = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.10, 0.11, 0.10),
        metallic: 0.6,
        perceptual_roughness: 0.45,
        ..default()
    });
    let mat_lanterne = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(1.0, 0.78, 0.52) * 4000.0,
        ..default()
    });
    // Verre dépoli du globe éteint.
    let mat_lanterne_eteinte = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.62, 0.60, 0.55),
        perceptual_roughness: 0.35,
        ..default()
    });
    let poteau = maillages.add(Cylinder::new(0.09, 8.5));
    let bras = maillages.add(Cuboid::new(1.6, 0.08, 0.08));
    let lanterne = maillages.add(Cuboid::new(0.7, 0.14, 0.32));
    let camera_z = pose(Scene::Ny).0.z;
    let mut lampadaires: Vec<(f32, f32)> = Vec::new();
    for k in 0..7 {
        for (j, cote) in [-1.0_f32, 1.0].into_iter().enumerate() {
            lampadaires.push((
                cote * (DEMI_CHAUSSEE + 0.5),
                4.0 - k as f32 * 30.0 - j as f32 * 15.0,
            ));
        }
    }
    let mut par_distance: Vec<usize> = (0..lampadaires.len()).collect();
    par_distance.sort_by(|a, b| {
        (lampadaires[*a].1 - camera_z)
            .abs()
            .total_cmp(&(lampadaires[*b].1 - camera_z).abs())
    });
    let intensite = lumens_spot(10_000.0, 1.0);
    for (rang, &idx) in par_distance.iter().enumerate() {
        let (x, z) = lampadaires[idx];
        let vers_route = -x.signum();
        commandes.spawn((
            Mesh3d(poteau.clone()),
            MeshMaterial3d(mat_poteau.clone()),
            Transform::from_xyz(x, 4.25, z),
        ));
        commandes.spawn((
            Mesh3d(bras.clone()),
            MeshMaterial3d(mat_poteau.clone()),
            Transform::from_xyz(x + vers_route * 0.8, 8.45, z),
        ));
        let mut l = commandes.spawn((
            Name::new(format!("Lampadaire {idx}")),
            SpotLight {
                intensity: intensite,
                range: 34.0,
                radius: 0.2,
                color: Color::srgb(1.0, 0.80, 0.56),
                outer_angle: 1.0,
                inner_angle: 0.35,
                shadow_maps_enabled: avant && rang < 4,
                ..default()
            },
            Transform::from_xyz(x + vers_route * 1.5, 8.25, z)
                .looking_at(Vec3::new(x + vers_route * 4.0, 0.0, z), Vec3::X),
        ));
        if !avant {
            l.insert(LumiereLocale::new(intensite).fondu(80.0, 120.0).avec_ombre());
        }
        let id = l.id();
        let mut globe = commandes.spawn((
            Mesh3d(lanterne.clone()),
            MeshMaterial3d(mat_lanterne.clone()),
            Transform::from_xyz(x + vers_route * 1.5, 8.35, z),
            bevy::light::NotShadowCaster,
            // Hors des sondes : le reflet du globe vient de son spot (voir mcf_ambiance::sondes).
            mcf_ambiance::sondes::couches_hors_sondes(),
        ));
        if !avant {
            // Le globe s'éteint avec son lampadaire (le jour, avec `--heure`).
            globe.insert(TubeLumineux {
                lumiere: id,
                allume: mat_lanterne.clone(),
                eteint: mat_lanterne_eteinte.clone(),
                motif: Motif::Fixe,
                graine: idx as u32,
            });
        }
    }
    // Enseignes au néon.
    let rose = LinearRgba::rgb(1.0, 0.08, 0.30);
    let lettre_v = Vec3::new(0.06, 0.75, 0.55);
    poser_enseigne(
        &mut commandes,
        &mut maillages,
        &mut materiaux,
        Enseigne {
            nom: "Néon HOTEL",
            lumiere: Vec3::new(-9.0, 7.0, -19.3),
            couleur: rose,
            lumens: 2_500.0,
            portee: 16.0,
            motif: Motif::Panne { salves_par_min: 3.0 },
            graine: 11,
            tubes: (0..5)
                .map(|k| {
                    // H O T E L du haut vers le bas ; le T (k = 2) meurt.
                    let motif = if k == 2 { Motif::Mourant } else { Motif::Fixe };
                    (
                        Vec3::new(-9.0, 9.0 - k as f32 * 1.0, -19.88),
                        Vec3::new(lettre_v.z, lettre_v.y, lettre_v.x),
                        motif,
                    )
                })
                .chain([
                    (
                        Vec3::new(-9.42, 7.0, -19.88),
                        Vec3::new(0.04, 5.3, 0.04),
                        Motif::Fixe,
                    ),
                    (
                        Vec3::new(-8.58, 7.0, -19.88),
                        Vec3::new(0.04, 5.3, 0.04),
                        Motif::Fixe,
                    ),
                ])
                .collect(),
        },
        avant,
    );
    // Panneau qui porte HOTEL (perpendiculaire à la façade).
    commandes.spawn((
        Mesh3d(maillages.add(Cuboid::new(1.0, 5.6, 0.15))),
        MeshMaterial3d(mat_fer.clone()),
        Transform::from_xyz(-9.0, 7.0, -20.0),
    ));
    let bleu = LinearRgba::rgb(0.15, 0.45, 1.0);
    poser_enseigne(
        &mut commandes,
        &mut maillages,
        &mut materiaux,
        Enseigne {
            nom: "Néon BAR",
            lumiere: Vec3::new(9.2, 4.3, -12.7),
            couleur: bleu,
            lumens: 1_800.0,
            portee: 14.0,
            motif: Motif::Fixe,
            graine: 12,
            tubes: (0..3)
                .map(|k| {
                    (
                        Vec3::new(facade_x - 0.05, 4.3, -12.0 - k as f32 * 0.7),
                        Vec3::new(0.06, 0.6, 0.5),
                        Motif::Fixe,
                    )
                })
                .collect(),
        },
        avant,
    );
    poser_enseigne(
        &mut commandes,
        &mut maillages,
        &mut materiaux,
        Enseigne {
            nom: "Néon OPEN",
            lumiere: Vec3::new(9.3, 2.3, -31.0),
            couleur: LinearRgba::rgb(1.0, 0.10, 0.04),
            lumens: 700.0,
            portee: 8.0,
            motif: Motif::Clignotant {
                periode_s: 1.6,
                part_allumee: 0.65,
            },
            graine: 13,
            tubes: (0..4)
                .map(|k| {
                    (
                        Vec3::new(facade_x - 0.06, 2.3, -30.4 - k as f32 * 0.4),
                        Vec3::new(0.05, 0.35, 0.3),
                        Motif::Fixe,
                    )
                })
                .collect(),
        },
        avant,
    );
    poser_enseigne(
        &mut commandes,
        &mut maillages,
        &mut materiaux,
        Enseigne {
            nom: "Néon PIZZA",
            lumiere: Vec3::new(-9.2, 4.6, -46.0),
            couleur: LinearRgba::rgb(0.10, 1.0, 0.70),
            lumens: 1_500.0,
            portee: 14.0,
            motif: Motif::Panne { salves_par_min: 8.0 },
            graine: 14,
            tubes: (0..5)
                .map(|k| {
                    (
                        Vec3::new(-(facade_x - 0.05), 4.6, -44.6 - k as f32 * 0.6),
                        Vec3::new(0.06, 0.5, 0.42),
                        Motif::Fixe,
                    )
                })
                .collect(),
        },
        avant,
    );
    // Feu rouge au carrefour.
    commandes.spawn((
        Mesh3d(maillages.add(Cylinder::new(0.07, 5.2))),
        MeshMaterial3d(mat_poteau.clone()),
        Transform::from_xyz(6.6, 2.6, CARREFOUR[1] + 0.5),
    ));
    commandes.spawn((
        Mesh3d(maillages.add(Cuboid::new(0.35, 1.0, 0.3))),
        MeshMaterial3d(mat_fer.clone()),
        Transform::from_xyz(6.6, 5.4, CARREFOUR[1] + 0.5),
    ));
    commandes.spawn((
        Mesh3d(maillages.add(Sphere::new(0.11))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(1.0, 0.04, 0.02) * 1500.0,
            ..default()
        })),
        Transform::from_xyz(6.6, 5.7, CARREFOUR[1] + 0.68),
        bevy::light::NotShadowCaster,
        mcf_ambiance::sondes::couches_hors_sondes(),
    ));
    commandes.spawn((
        PointLight {
            intensity: 400.0,
            range: 12.0,
            color: Color::srgb(1.0, 0.08, 0.04),
            ..default()
        },
        Transform::from_xyz(6.6, 5.7, CARREFOUR[1] + 0.9),
    ));
    // Taxi garé, feux arrière allumés.
    let taxi = Vec3::new(4.3, 0.0, -24.0);
    commandes.spawn((
        Name::new("Taxi (bloc)"),
        Mesh3d(maillages.add(Cuboid::new(1.9, 1.45, 5.0))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::srgb(0.95, 0.68, 0.06),
            metallic: 0.3,
            perceptual_roughness: 0.3,
            ..default()
        })),
        Transform::from_translation(taxi + Vec3::Y * 0.78),
    ));
    let mat_feu_arriere = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(1.0, 0.03, 0.02) * 300.0,
        ..default()
    });
    let feu = maillages.add(Cuboid::new(0.3, 0.15, 0.05));
    for cote in [-1.0_f32, 1.0] {
        commandes.spawn((
            Mesh3d(feu.clone()),
            MeshMaterial3d(mat_feu_arriere.clone()),
            Transform::from_translation(taxi + Vec3::new(cote * 0.7, 0.95, 2.52)),
            bevy::light::NotShadowCaster,
        ));
    }
    if args.sondes {
        // Sondes de reflet (#188, étape A) : boîtes de 22 m (façade à façade, x = ±10) sur 24 m de haut
        // (y = −6 à 18 : point de capture à 6 m, au niveau des enseignes) et 44 m de long, posées tous les 40 m.
        // 4 m de recouvrement et un fondu sur z : pas de couture entre deux sondes.
        for k in 0..5 {
            commandes.spawn((
                Name::new(format!("Sonde de reflet {k}")),
                mcf_ambiance::sondes::SondeReflet::default(),
                bevy::light::LightProbe {
                    falloff: Vec3::new(0.0, 0.0, 0.18),
                },
                Transform::from_xyz(0.0, 6.0, 0.0 - 40.0 * k as f32).with_scale(Vec3::new(22.0, 24.0, 44.0)),
            ));
        }
    }
    info!(
        "ny{} : {} lampadaires, {vitrines_eclairees} vitrines éclairées, 4 enseignes",
        if avant { " (avant)" } else { "" },
        lampadaires.len()
    );
}

/// Capture : `MCF_CAPTURE=<chemin.png>` après `MCF_IMAGES` images (600 par défaut), puis fermeture.
fn capture(
    mut commandes: Commands,
    cible: Option<Res<CibleHorsEcran>>,
    mut images: Local<u32>,
    mut sortie: MessageWriter<AppExit>,
) {
    let Ok(chemin) = std::env::var("MCF_CAPTURE") else {
        return;
    };
    let n: u32 = std::env::var("MCF_IMAGES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(600);
    *images += 1;
    if *images == n {
        let capture = match cible {
            Some(c) => Screenshot::image(c.0.clone()),
            None => Screenshot::primary_window(),
        };
        commandes.spawn(capture).observe(save_to_disk(chemin));
    }
    if *images == n + 20 {
        sortie.write(AppExit::Success);
    }
}

/// `--heure` : ciel étoilé (le moteur pose son maillage et son matériau, puis le règle selon l'heure).
fn ciel_etoile(mut commandes: Commands) {
    commandes.spawn(EtoilesDuCycle);
}

/// `--heure` : les lumières locales s'allument selon le soleil. Spots = lampadaires ; lumières ponctuelles =
/// vitrines et enseignes (allumées plus tôt).
fn allumage_de_nuit(
    mut commandes: Commands,
    lumieres: Query<(Entity, Has<SpotLight>), (With<LumiereLocale>, Without<AllumageDeNuit>)>,
) {
    for (entite, spot) in &lumieres {
        commandes.entity(entite).insert(if spot {
            AllumageDeNuit::Lampadaire
        } else {
            AllumageDeNuit::Enseigne
        });
    }
}

/// `--vitesse` : l'heure avance (1 = règle du jeu, 1 jour en 48 min réelles).
fn avancer_heure(temps: Res<Time>, args: Res<Args>, mut heure: ResMut<HeureDuMonde>) {
    heure.avancer(temps.delta_secs_f64() * f64::from(args.vitesse) * 24.0 / (48.0 * 60.0));
}

/// Coupe le tri des lumières sur le GPU (`GlobalClusterSettings::gpu_clustering = None`, prévu par Bevy).
fn clustering_cpu(reglages: Option<ResMut<bevy::light::cluster::GlobalClusterSettings>>) {
    match reglages {
        Some(mut r) => {
            r.gpu_clustering = None;
            info!("tri des lumières : CPU (--clustering cpu)");
        }
        None => warn!("GlobalClusterSettings absent : --clustering cpu sans effet"),
    }
}

/// Intensité Bevy d'un spot qui envoie `flux` lumens DANS son cône de demi-angle `angle_ext` (rad).
///
/// Piège Bevy (`SpotLight::intensity`) : la valeur est le flux d'une source qui éclairerait dans toutes les
/// directions ; le cône n'en reçoit que la part 2π(1 − cos θ) / 4π. Sans cette conversion, un lampadaire de
/// 12 000 lm rend 4 à 7 fois moins de lumière au sol (constat A1, rue S2 noire sous les lampadaires).
fn lumens_spot(flux: f32, angle_ext: f32) -> f32 {
    let part_du_cone = (1.0 - ops::cos(angle_ext.clamp(0.01, std::f32::consts::FRAC_PI_2))) * 0.5;
    flux / part_du_cone
}

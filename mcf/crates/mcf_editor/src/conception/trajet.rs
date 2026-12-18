//! Trajet de mesure (consigne C-2026-12-15-E3, `mcf/docs/streaming-bati.md`, étape a) : `MCF_TRAJET=<fichier>`
//! rejoue un parcours fixe de la caméra 3D, enregistre chaque image avec `mcf_bench` (pire image, p99, mémoire,
//! maillages dessinés), écrit les résultats puis quitte. Outil d'essai : sans la variable, rien ne change.
//!
//! Fichier (JSON, au plus [`OCTETS_MAX`] octets et [`CLES_MAX`] points, valeurs finies) :
//! `{ "nom": "voiture", "relatif_sol": true, "cles": [ { "t": 0, "oeil": [x, y, z], "vise": [x, y, z] }, … ] }`.
//! `relatif_sol` : `y` compté depuis le terrain sous le point (une voiture à 1,6 m, un survol à 150 m).
//! Autres variables : `MCF_TRAJET_CHAUFFE` (s, défaut 20 : ouverture de la carte et shaders), `MCF_BENCH_OUT`
//! (dossier des résultats, voir `mcf_bench`), `MCF_TRAJET_SANS_VSYNC=1` (fenêtre en `AutoNoVsync` : temps d'image
//! réel, pas arrondi au balayage de l'écran ; agit aussi sans `MCF_TRAJET`, pour les mesures par le pont distant).

use std::path::Path;

use bevy::prelude::*;
use mcf_bench::{BenchPlugin, BenchSettings, CameraKey, CameraPath};
use mcf_meteo::materiau_meteo::MateriauMeteo;
use serde::Deserialize;

use super::camera::Orbite;
use super::{Disposition, Edition, Projet};

/// Taille maximale du fichier de trajet (octets).
const OCTETS_MAX: u64 = 1 << 20;
/// Points de passage au plus.
const CLES_MAX: usize = 10_000;
/// Chauffe par défaut (s).
const CHAUFFE_DEFAUT_S: f32 = 20.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fichier {
    nom: String,
    #[serde(default)]
    relatif_sol: bool,
    cles: Vec<Cle>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cle {
    t: f32,
    oeil: [f32; 3],
    vise: [f32; 3],
}

/// Trajet lu et validé.
#[derive(Resource, Debug, Clone)]
struct Trajet {
    relatif_sol: bool,
    chemin: CameraPath,
    chauffe_s: f32,
}

/// Lit et valide le texte d'un trajet. Erreur : message lisible.
fn lire(texte: &str) -> Result<(String, bool, CameraPath), String> {
    let f: Fichier = serde_json::from_str(texte).map_err(|e| format!("trajet illisible : {e}"))?;
    if f.cles.len() > CLES_MAX {
        return Err(format!("trajet : {} points, {CLES_MAX} au plus", f.cles.len()));
    }
    if f.nom.is_empty()
        || f.nom.len() > 64
        || !f
            .nom
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("trajet : « nom » de 1 à 64 caractères [A-Za-z0-9_-]".into());
    }
    let cles = f
        .cles
        .iter()
        .map(|c| CameraKey {
            time: c.t,
            position: Vec3::from_array(c.oeil),
            look_at: Vec3::from_array(c.vise),
        })
        .collect();
    let chemin = CameraPath::new(cles).ok_or("trajet : au moins 2 points, instants finis et croissants")?;
    Ok((f.nom, f.relatif_sol, chemin))
}

fn lire_fichier(chemin: &Path) -> Result<(String, bool, CameraPath), String> {
    let taille = std::fs::metadata(chemin)
        .map_err(|e| format!("trajet {} : {e}", chemin.display()))?
        .len();
    if taille > OCTETS_MAX {
        return Err(format!("trajet : {taille} octets, {OCTETS_MAX} au plus"));
    }
    let texte = std::fs::read_to_string(chemin).map_err(|e| format!("trajet {} : {e}", chemin.display()))?;
    lire(&texte)
}

/// Ajoute la mesure si `MCF_TRAJET` est posée. Un trajet refusé est signalé et la mesure n'a pas lieu.
pub fn installer(app: &mut App) {
    // Sans vsync aussi sans trajet : mesures par le pont distant (`image_ms` de `mcf.etat`, consigne N3).
    if std::env::var("MCF_TRAJET_SANS_VSYNC").is_ok_and(|v| v == "1") {
        app.add_systems(Startup, sans_vsync);
    }
    if let Some(essai) = EssaiOmbres::lire() {
        info!("Essai des ombres : {essai:?}");
        app.insert_resource(essai)
            .add_systems(PostUpdate, essai_ombres)
            .add_systems(Last, journal_ombres)
            .add_systems(PostUpdate, (essai_une_camera, essai_temoin, essai_sans_minicarte))
            .add_systems(Last, journal_repartition);
    }
    let Some(chemin) = std::env::var_os("MCF_TRAJET") else {
        return;
    };
    let (nom, relatif_sol, chemin) = match lire_fichier(Path::new(&chemin)) {
        Ok(t) => t,
        Err(e) => {
            error!("{e}");
            return;
        }
    };
    let chauffe_s = std::env::var("MCF_TRAJET_CHAUFFE")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite() && (0.0..=600.0).contains(v))
        .unwrap_or(CHAUFFE_DEFAUT_S);
    let mut reglages = BenchSettings::new(&format!("editeur-{nom}")).note("trajet", &nom);
    reglages.warmup_secs = chauffe_s;
    reglages.duration_secs = chemin.duration();
    info!(
        "Trajet de mesure « {nom} » : {:.0} s après {chauffe_s:.0} s de chauffe.",
        chemin.duration()
    );
    app.add_plugins(BenchPlugin(reglages))
        .insert_resource(Trajet {
            relatif_sol,
            chemin,
            chauffe_s,
        })
        .add_systems(Update, (suivre, diagnostiquer));
}

/// Fenêtre principale sans synchronisation verticale (`MCF_TRAJET_SANS_VSYNC=1`).
fn sans_vsync(mut fenetres: Query<&mut Window, With<bevy::window::PrimaryWindow>>) {
    for mut f in &mut fenetres {
        f.present_mode = bevy::window::PresentMode::AutoNoVsync;
    }
    info!("Mesure : fenêtre sans vsync (AutoNoVsync).");
}

/// Période du diagnostic des changements (s).
const PERIODE_DIAGNOSTIC_S: f32 = 2.0;

/// Cumul des changements depuis le dernier journal du diagnostic.
#[derive(Default)]
struct Cumul {
    images: u32,
    debut_s: f32,
    /// Événements « modifié » / « ajouté » : matériaux météo, matériaux standard, maillages, images.
    meteo: (u32, u32),
    standard: (u32, u32),
    maillages: (u32, u32),
    textures: (u32, u32),
    /// Entités dessinées dont le matériau ou la pose a changé.
    materiau_change: u32,
    pose_changee: u32,
}

fn compter<A: Asset>(evenements: &mut MessageReader<AssetEvent<A>>, n: &mut (u32, u32)) {
    for ev in evenements.read() {
        match ev {
            AssetEvent::Modified { .. } => n.0 += 1,
            AssetEvent::Added { .. } => n.1 += 1,
            _ => {}
        }
    }
}

/// Diagnostic du coût constant du rendu (E3) : toutes les [`PERIODE_DIAGNOSTIC_S`] s, journal des changements par
/// image (un changement refait la préparation du rendu de l'asset ou de l'entité) et des matériaux météo dont une
/// texture n'est pas chargée (Bevy réessaie leur groupe de liaison à chaque image).
#[allow(clippy::too_many_arguments)]
fn diagnostiquer(
    temps: Res<Time<Real>>,
    mut cumul: Local<Cumul>,
    mut ev_meteo: MessageReader<AssetEvent<MateriauMeteo>>,
    mut ev_standard: MessageReader<AssetEvent<StandardMaterial>>,
    mut ev_maillages: MessageReader<AssetEvent<Mesh>>,
    mut ev_textures: MessageReader<AssetEvent<Image>>,
    materiaux_changes: Query<
        (),
        (
            With<Mesh3d>,
            Or<(
                Changed<MeshMaterial3d<StandardMaterial>>,
                Changed<MeshMaterial3d<MateriauMeteo>>,
            )>,
        ),
    >,
    poses_changees: Query<(), (With<Mesh3d>, Changed<GlobalTransform>)>,
    meteo: Res<Assets<MateriauMeteo>>,
    images: Res<Assets<Image>>,
    entites: Query<(), With<Mesh3d>>,
) {
    let c = &mut *cumul;
    compter(&mut ev_meteo, &mut c.meteo);
    compter(&mut ev_standard, &mut c.standard);
    compter(&mut ev_maillages, &mut c.maillages);
    compter(&mut ev_textures, &mut c.textures);
    c.materiau_change += materiaux_changes.iter().count() as u32;
    c.pose_changee += poses_changees.iter().count() as u32;
    c.images += 1;
    let maintenant = temps.elapsed_secs();
    if maintenant - c.debut_s < PERIODE_DIAGNOSTIC_S {
        return;
    }
    let absente = |h: &Handle<Image>| images.get(h).is_none();
    let sans_texture = meteo
        .iter()
        .filter(|(_, m)| {
            let e = &m.extension;
            let b = &m.base;
            [&e.carte_abris, &e.carte_rivage, &e.carte_eau, &e.carte_peinture]
                .into_iter()
                .any(absente)
                || [&e.sol_couleur, &e.sol_normale, &e.sol_arm]
                    .into_iter()
                    .flatten()
                    .any(absente)
                || [
                    &b.base_color_texture,
                    &b.normal_map_texture,
                    &b.metallic_roughness_texture,
                    &b.occlusion_texture,
                    &b.emissive_texture,
                ]
                .into_iter()
                .flatten()
                .any(absente)
        })
        .count();
    let n = c.images.max(1) as f32;
    let par = |v: (u32, u32)| format!("{:.1} modif. / {:.1} ajout", v.0 as f32 / n, v.1 as f32 / n);
    info!(
        "diagnostic E3 ({} images) : par image, matériaux météo {}, standard {}, maillages {}, textures {} ; \
         entités : matériau changé {:.1}, pose changée {:.1} ; {} entités maillées ; matériaux météo : {} dont {} \
         avec une texture absente",
        c.images,
        par(c.meteo),
        par(c.standard),
        par(c.maillages),
        par(c.textures),
        c.materiau_change as f32 / n,
        c.pose_changee as f32 / n,
        entites.iter().count(),
        meteo.len(),
        sans_texture,
    );
    *c = Cumul {
        debut_s: maintenant,
        ..default()
    };
}

/// Lacet, tangage et distance de l'orbite qui place l'œil en `oeil` en visant `vise` (inverse de
/// `camera::direction`).
fn orbite_vers(oeil: Vec3, vise: Vec3) -> (f32, f32, f32) {
    let d = oeil - vise;
    let distance = d.length().max(0.05);
    let u = d / distance;
    (
        bevy::math::ops::atan2(u.x, u.z),
        bevy::math::ops::asin(u.y.clamp(-1.0, 1.0)),
        distance,
    )
}

/// Place la caméra 3D sur le trajet (au départ pendant la chauffe), en 3D seule.
fn suivre(
    temps: Res<Time<Real>>,
    trajet: Res<Trajet>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
    mut orbite: ResMut<Orbite>,
) {
    if edition.disposition != Disposition::Perspective {
        edition.disposition = Disposition::Perspective;
    }
    let t = (temps.elapsed_secs() - trajet.chauffe_s).max(0.0);
    let (mut oeil, mut vise) = trajet.chemin.sample(t);
    if trajet.relatif_sol {
        let terrain = &projet.carte.derive().terrain;
        let sol = |p: Vec3| terrain.hauteur([f64::from(p.x), f64::from(p.z)]) as f32;
        oeil.y += sol(oeil);
        vise.y += sol(vise);
    }
    let (lacet, tangage, distance) = orbite_vers(oeil, vise);
    orbite.cible = vise;
    orbite.elevation = 0.0;
    orbite.lacet = lacet;
    orbite.tangage = tangage;
    orbite.distance = distance;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbite_inverse_de_la_direction() {
        let (oeil, vise) = (Vec3::new(10.0, 5.0, -3.0), Vec3::new(2.0, 1.0, 4.0));
        let (l, t, d) = orbite_vers(oeil, vise);
        let o = vise + super::super::camera::direction(l, t) * d;
        assert!((o - oeil).length() < 1e-4, "{o}");
    }

    #[test]
    fn trajet_valide_et_refus() {
        let ok = r#"{"nom":"voiture","relatif_sol":true,"cles":[
            {"t":0,"oeil":[0,1.6,0],"vise":[0,1.6,-10]},{"t":5,"oeil":[0,1.6,-70],"vise":[0,1.6,-80]}]}"#;
        let (nom, rel, c) = lire(ok).expect("valide");
        assert_eq!((nom.as_str(), rel), ("voiture", true));
        assert!((c.duration() - 5.0).abs() < 1e-6);
        assert!(
            lire(r#"{"nom":"x","cles":[{"t":0,"oeil":[0,0,0],"vise":[0,0,1]}]}"#).is_err(),
            "1 point"
        );
        assert!(lire(r#"{"nom":"../x","cles":[]}"#).is_err(), "nom refusé");
        assert!(
            lire(r#"{"nom":"x","inconnu":1,"cles":[]}"#).is_err(),
            "champ inconnu"
        );
        let decroissant = r#"{"nom":"x","cles":[{"t":2,"oeil":[0,0,0],"vise":[0,0,1]},
            {"t":1,"oeil":[0,0,0],"vise":[0,0,1]}]}"#;
        assert!(lire(decroissant).is_err());
    }
}

/// Essai des ombres portées (E3, outil d'essai derrière la feature `trajet`) : `MCF_ESSAI_OMBRES` = liste séparée
/// par des virgules de `sans-ciel` (sans lumière du ciel sur les caméras), `sans-brume` (sans brume ni rayons
/// volumétriques), `biais0` (biais d'ombre à 0), `standard` (terrain en `StandardMaterial` gris simple, à la place
/// des matériaux météo et peint), `une-camera`, `sans-ombres`, `temoin`, `repartition` (journal `REPARTITION` des
/// entités maillées visibles par vue et par catégorie), `sans-minicarte` (Plan inactif hors disposition « plan »), `sans-lod-origine` (`ShadowLodOrigin` retiré des caméras :
/// preuve du `[bevy-patch]` des vues d'ombre, C-2026-12-15-E7) ;
/// `MCF_ESSAI_SOLEIL_DEG` = hauteur du soleil (°, 1 à 89).
#[derive(Resource, Debug, Default, Clone)]
struct EssaiOmbres {
    sans_ciel: bool,
    sans_brume: bool,
    biais0: bool,
    standard: bool,
    une_camera: bool,
    sans_ombres: bool,
    temoin: bool,
    /// Journal des entités maillées visibles par vue et par catégorie (étape 0 du terrain lointain).
    repartition: bool,
    /// Caméra Plan inactive hors disposition « plan » : vue 3D sans mini-carte (étape 0 du terrain lointain).
    sans_minicarte: bool,
    /// `ShadowLodOrigin` retiré des caméras : les ombres des modèles à portée doivent rester (C-2026-12-15-E7).
    sans_lod_origine: bool,
    soleil_deg: Option<f32>,
}

impl EssaiOmbres {
    fn lire() -> Option<Self> {
        let liste = std::env::var("MCF_ESSAI_OMBRES").unwrap_or_default();
        let a = |mot: &str| liste.split(',').any(|m| m.trim() == mot);
        let soleil_deg = std::env::var("MCF_ESSAI_SOLEIL_DEG")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| (1.0..=89.0).contains(v));
        let e = Self {
            sans_ciel: a("sans-ciel"),
            sans_brume: a("sans-brume"),
            biais0: a("biais0"),
            standard: a("standard"),
            une_camera: a("une-camera"),
            sans_ombres: a("sans-ombres"),
            temoin: a("temoin"),
            repartition: a("repartition"),
            sans_minicarte: a("sans-minicarte"),
            sans_lod_origine: a("sans-lod-origine"),
            soleil_deg,
        };
        (e.sans_ciel
            || e.sans_brume
            || e.biais0
            || e.standard
            || e.une_camera
            || e.sans_ombres
            || e.temoin
            || e.repartition
            || e.sans_minicarte
            || e.sans_lod_origine
            || e.soleil_deg.is_some())
        .then_some(e)
    }
}

/// Applique [`EssaiOmbres`] à chaque image (le reste de l'éditeur peut remettre ses réglages).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn essai_ombres(
    mut commandes: Commands,
    essai: Res<EssaiOmbres>,
    mut gris: Local<Option<Handle<StandardMaterial>>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    cameras: Query<
        Entity,
        (
            With<Camera3d>,
            Or<(
                With<bevy::light::AtmosphereEnvironmentMapLight>,
                With<bevy::light::EnvironmentMapLight>,
                With<bevy::light::VolumetricFog>,
            )>,
        ),
    >,
    mut soleils: Query<(
        Entity,
        &mut DirectionalLight,
        &mut Transform,
        Has<bevy::light::VolumetricLight>,
    )>,
    terrain: Query<
        Entity,
        (
            With<mcf_monde::rendu::EmpriseTerrain>,
            Or<(
                With<MeshMaterial3d<MateriauMeteo>>,
                With<MeshMaterial3d<super::sol_peint::MateriauPlanPeint>>,
            )>,
        ),
    >,
    origines_lod: Query<Entity, With<bevy::camera::ShadowLodOrigin>>,
) {
    if essai.sans_lod_origine {
        for e in &origines_lod {
            commandes.entity(e).remove::<bevy::camera::ShadowLodOrigin>();
        }
    }
    for e in &cameras {
        let mut c = commandes.entity(e);
        if essai.sans_ciel {
            c.remove::<(
                bevy::light::AtmosphereEnvironmentMapLight,
                bevy::light::EnvironmentMapLight,
            )>();
        }
        if essai.sans_brume {
            c.remove::<bevy::light::VolumetricFog>();
        }
    }
    for (e, mut l, mut t, rayons) in &mut soleils {
        if !l.shadow_maps_enabled {
            continue;
        }
        if essai.sans_brume && rayons {
            commandes.entity(e).remove::<bevy::light::VolumetricLight>();
        }
        if essai.biais0 {
            l.shadow_depth_bias = 0.0;
            l.shadow_normal_bias = 0.0;
        }
        if let Some(h) = essai.soleil_deg {
            t.rotation = super::soleil(h, super::AZIMUT_SOLEIL_DEG);
        }
        if essai.sans_ombres {
            l.shadow_maps_enabled = false;
        }
    }
    if essai.standard {
        let gris = gris
            .get_or_insert_with(|| {
                materiaux.add(StandardMaterial {
                    base_color: Color::srgb(0.55, 0.55, 0.5),
                    perceptual_roughness: 0.9,
                    ..default()
                })
            })
            .clone();
        for e in &terrain {
            commandes
                .entity(e)
                .remove::<(
                    MeshMaterial3d<MateriauMeteo>,
                    MeshMaterial3d<super::sol_peint::MateriauPlanPeint>,
                )>()
                .insert(MeshMaterial3d(gris.clone()));
        }
    }
}

/// Journal de l'état des ombres du soleil (essai E3), toutes les 120 images : visibilité, cascades, frustums et
/// nombre d'entités qui projettent une ombre, par vue.
#[allow(clippy::type_complexity)]
fn journal_ombres(
    mut image: Local<u32>,
    soleils: Query<(
        Entity,
        &DirectionalLight,
        &ViewVisibility,
        &InheritedVisibility,
        Option<&bevy::light::Cascades>,
        Option<&bevy::camera::primitives::CascadesFrusta>,
        Option<&bevy::camera::visibility::CascadesVisibleEntities>,
        Option<&bevy::camera::visibility::RenderLayers>,
        Option<&bevy::light::CascadeShadowConfig>,
    )>,
    cameras: Query<(Entity, &Camera, Option<&bevy::camera::visibility::RenderLayers>)>,
) {
    *image += 1;
    if !(*image).is_multiple_of(120) {
        return;
    }
    for (e, c, couches) in &cameras {
        info!(
            "OMBRES camera {e} actif={} ordre={} couches={couches:?}",
            c.is_active, c.order
        );
    }
    for (e, l, vv, iv, cascades, frusta, visibles, couches, config) in &soleils {
        let par_vue = |m: Option<Vec<(Entity, Vec<usize>)>>| m.unwrap_or_default();
        info!(
            "OMBRES soleil {e} lux={} ombres={} vue_visible={} herite={} couches={couches:?} bornes={:?} \
             cascades={:?} frustums={:?} casters={:?}",
            l.illuminance,
            l.shadow_maps_enabled,
            vv.get(),
            iv.get(),
            config.map(|c| c.bounds.clone()),
            cascades.map(|c| c.cascades.iter().map(|(v, l)| (*v, l.len())).collect::<Vec<_>>()),
            frusta.map(|f| f.frusta.iter().map(|(v, l)| (*v, l.len())).collect::<Vec<_>>()),
            par_vue(visibles.map(|v| {
                v.entities
                    .iter()
                    .map(|(v, l)| (*v, l.iter().map(|c| c.entities.len()).collect()))
                    .collect()
            })),
        );
    }
}

/// Essai `une-camera` : seule la caméra d'ordre 0 (vue 3D) reste active.
fn essai_une_camera(essai: Res<EssaiOmbres>, mut cameras: Query<&mut Camera>) {
    if !essai.une_camera {
        return;
    }
    for mut c in &mut cameras {
        if c.order != 0 && c.is_active {
            c.is_active = false;
        }
    }
}

/// Essai `temoin` : un cube de 3 m sur une dalle de 30 m, en `StandardMaterial`, sans portée d'affichage, posés
/// 10 m au-dessus de la cible de la vue « bat30 ». Si le cube ne fait pas d'ombre sur la dalle,
/// la lecture des ombres est en cause, pas nos matériaux.
fn essai_temoin(
    mut commandes: Commands,
    essai: Res<EssaiOmbres>,
    mut fait: Local<bool>,
    orbite: Option<Res<Orbite>>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
) {
    if !essai.temoin || *fait {
        return;
    }
    // Attend que la caméra vise la vue « bat30 » de l'essai (captures sh).
    let Some(o) = orbite.filter(|o| o.cible.xz().distance(Vec2::new(-11_102.5, 8_364.8)) < 5.0) else {
        return;
    };
    *fait = true;
    let base = o.cible + Vec3::Y * 10.0;
    let gris = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.7, 0.7, 0.7),
        perceptual_roughness: 0.9,
        ..default()
    });
    let couche = bevy::camera::visibility::RenderLayers::from_layers(&[0, super::COUCHE_3D]);
    commandes.spawn((
        Mesh3d(maillages.add(Cuboid::new(30.0, 0.2, 30.0))),
        MeshMaterial3d(gris.clone()),
        Transform::from_translation(base),
        couche.clone(),
    ));
    commandes.spawn((
        Mesh3d(maillages.add(Cuboid::new(3.0, 3.0, 3.0))),
        MeshMaterial3d(gris),
        Transform::from_translation(base + Vec3::Y * 1.6),
        couche,
    ));
    info!("OMBRES témoin posé en {base}");
}

/// Essai `sans-minicarte` : hors disposition « plan », la caméra Plan (mini-carte ou vue partagée) reste inactive.
/// Mesure de ce que coûte la scène Plan pendant la vue 3D (`mcf/docs/e3-terrain-lointain.md`, étape 0).
fn essai_sans_minicarte(
    essai: Res<EssaiOmbres>,
    edition: Res<Edition>,
    mut cameras: Query<(&super::camera::Vue, &mut Camera)>,
) {
    if !essai.sans_minicarte || edition.disposition == Disposition::Plan {
        return;
    }
    for (vue, mut c) in &mut cameras {
        if *vue == super::camera::Vue::Plan && c.is_active {
            c.is_active = false;
        }
    }
}

/// Catégories du journal `REPARTITION`.
const CATEGORIES: [&str; 10] = [
    "grossier",
    "fin",
    "plan_terrain",
    "plan_courbes",
    "plan_autre",
    "bati",
    "modeles",
    "decor",
    "nature",
    "autre",
];
/// Catégorie `autre` (dernier rang de [`CATEGORIES`]).
const AUTRE: usize = CATEGORIES.len() - 1;
/// Ancêtres examinés au plus pour classer une entité (modèles glTF : racine, scène, nœuds).
const ANCETRES_MAX: usize = 12;

/// Marqueurs qui classent une entité, sur elle ou sur un ancêtre.
type Marqueurs = (
    Has<mcf_monde::rendu::MorceauGrossier>,
    Has<mcf_monde::rendu::TuileFine>,
    Option<&'static super::scene::Partie>,
    Has<mcf_monde::rendu::EmpriseTerrain>,
    Has<mcf_monde::rendu::bati::PartieBati>,
    Has<mcf_monde::rendu::bati::ModeleBatiment>,
    Has<super::modeles::ModeleBatiment>,
    Has<super::decor::ModeleDecor>,
    Has<mcf_monde::rendu::nature::ChunkNature>,
    Has<crate::RoadSurface>,
);

/// Rang dans [`CATEGORIES`] d'une entité d'après ses marqueurs, `None` si aucun ne la classe.
fn categorie(m: <Marqueurs as bevy::ecs::query::QueryData>::Item<'_, '_>) -> Option<usize> {
    use super::scene::Partie;
    let (grossier, fin, partie, emprise, partie_bati, modele_monde, modele, decor, nature, route) = m;
    Some(if grossier {
        0
    } else if fin {
        1
    } else if partie == Some(&Partie::Terrain) {
        // Morceau du Plan : porte l'emprise (peinture) ; courbes de niveau : sans emprise.
        if emprise { 2 } else { 3 }
    } else if partie == Some(&Partie::Bati) || partie_bati {
        5
    } else if partie.is_some() {
        4
    } else if modele_monde || modele {
        6
    } else if decor {
        7
    } else if nature {
        8
    } else if route {
        AUTRE
    } else {
        return None;
    })
}

/// Journal de répartition (essai `repartition`, toutes les 120 images) : par caméra, entités `Mesh3d` visibles et
/// matériaux distincts, par catégorie (`mcf/docs/e3-terrain-lointain.md`, étape 0). Une ligne par caméra :
/// `REPARTITION camera <e> vue=<Plan|Perspective|-> actif=<b> ordre=<n> total=<n> grossier=<entités>/<matériaux> …`.
#[allow(clippy::type_complexity)]
fn journal_repartition(
    essai: Res<EssaiOmbres>,
    mut image: Local<u32>,
    cameras: Query<(
        Entity,
        &Camera,
        Option<&super::camera::Vue>,
        &bevy::camera::visibility::VisibleEntities,
    )>,
    marqueurs: Query<Marqueurs>,
    parents: Query<&ChildOf>,
    materiaux: Query<(
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&MeshMaterial3d<MateriauMeteo>>,
        Option<&MeshMaterial3d<super::sol_peint::MateriauPlanPeint>>,
    )>,
) {
    if !essai.repartition {
        return;
    }
    *image += 1;
    if !(*image).is_multiple_of(120) {
        return;
    }
    let classer = |e: Entity| -> usize {
        let mut courant = e;
        for _ in 0..ANCETRES_MAX {
            if let Some(c) = marqueurs.get(courant).ok().and_then(categorie) {
                return c;
            }
            match parents.get(courant) {
                Ok(p) => courant = p.parent(),
                Err(_) => break,
            }
        }
        AUTRE
    };
    for (e, camera, vue, visibles) in &cameras {
        let mut entites = [0usize; CATEGORIES.len()];
        let mut distincts: [bevy::platform::collections::HashSet<(u8, bevy::asset::UntypedAssetId)>;
            CATEGORIES.len()] = Default::default();
        let liste = visibles.get(std::any::TypeId::of::<Mesh3d>());
        for &m in liste {
            let c = classer(m);
            entites[c] += 1;
            if let Ok((standard, meteo, peint)) = materiaux.get(m) {
                if let Some(h) = standard {
                    distincts[c].insert((0, h.id().untyped()));
                }
                if let Some(h) = meteo {
                    distincts[c].insert((1, h.id().untyped()));
                }
                if let Some(h) = peint {
                    distincts[c].insert((2, h.id().untyped()));
                }
            }
        }
        let detail = CATEGORIES
            .iter()
            .enumerate()
            .filter(|(i, _)| entites[*i] > 0)
            .map(|(i, nom)| format!("{nom}={}/{}", entites[i], distincts[i].len()))
            .collect::<Vec<_>>()
            .join(" ");
        info!(
            "REPARTITION camera {e} vue={} actif={} ordre={} total={} {detail}",
            vue.map_or("-".to_string(), |v| format!("{v:?}")),
            camera.is_active,
            camera.order,
            liste.len(),
        );
    }
}

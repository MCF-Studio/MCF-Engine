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

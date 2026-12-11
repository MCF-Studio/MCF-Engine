//! Ambiances de `voir_monde --ambiance <nom>` (consigne C-2026-12-11-VITRINE-ALAVAK) : le monde du jeu sous le ciel
//! de `mcf_ambiance` (atmosphère, soleil, brume lointaine), ou de nuit sous la pluie.
//!
//! - `soleil` : plein soleil (55°, sud-sud-ouest), air clair (aérosols × 8, visibilité ≈ 100 km).
//! - `coucher` : soleil à 4° à l'ouest-sud-ouest, aérosols × 15 (retour de Boss : une vue large était trop voilée
//!   avec × 30 à × 45).
//! - `matin-brume` : soleil à 7° à l'est, aérosols × 200 (le maximum : visibilité ≈ 4 km), brume par l'atmosphère
//!   seule (coût nul ; `--brume m` ajoute le `DistanceFog` de Bevy). Pas de brume volumétrique : son budget
//!   (≤ 1,5 ms, Boss) n'est pas tenu.
//! - `nuit-pluie` : nuit couverte, pluie et sol mouillé (`mcf_meteo`), lumière des lampadaires du décor, une sonde de
//!   reflet (`mcf_ambiance::sondes`) sur la cible.
//!
//! Réglages sans recompiler : `--soleil hauteur,azimut` (degrés, azimut depuis le nord), `--aerosols k`, `--ev ev100`,
//! `--brume m` (visibilité du `DistanceFog`, 0 = sans), `--lampe lm` (flux d'un lampadaire).
//!
//! Les lumières des lampadaires sont posées ici : le jeu n'en pose pas encore (voir la liste de la vitrine).

use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::light_consts::lux;
use bevy::light::{Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder, SunDisk};
use bevy::pbr::AtmosphereSettings;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use mcf_ambiance::brume;
use mcf_ambiance::sondes::{SondeReflet, couches_camera};
use mcf_meteo::{ChangerMeteo, EclaboussuresPluie, PresetMeteo, SurfacesMeteo};
use mcf_monde::Monde;

/// Ambiance de la vitrine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ambiance {
    Soleil,
    Coucher,
    MatinBrume,
    NuitPluie,
}

impl Ambiance {
    /// Lit le nom donné à `--ambiance`.
    pub fn lire(nom: &str) -> Result<Self, String> {
        Ok(match nom {
            "soleil" => Self::Soleil,
            "coucher" => Self::Coucher,
            "matin-brume" => Self::MatinBrume,
            "nuit-pluie" => Self::NuitPluie,
            autre => {
                return Err(format!(
                    "--ambiance : soleil, coucher, matin-brume ou nuit-pluie, pas {autre}"
                ));
            }
        })
    }

    /// Nom affiché (celui de la ligne de commande).
    pub fn nom(self) -> &'static str {
        match self {
            Self::Soleil => "soleil",
            Self::Coucher => "coucher",
            Self::MatinBrume => "matin-brume",
            Self::NuitPluie => "nuit-pluie",
        }
    }
}

/// Réglages d'une ambiance : valeurs par défaut de l'ambiance, sauf celles données sur la ligne de commande.
#[derive(Debug, Clone, PartialEq)]
pub struct Reglages {
    pub ambiance: Ambiance,
    /// Hauteur et azimut du soleil (degrés).
    pub soleil: Option<[f32; 2]>,
    /// Aérosols (× air pur, `mcf_ambiance::brume::milieu_terre`).
    pub aerosols: Option<f32>,
    pub ev100: Option<f32>,
    /// Visibilité du `DistanceFog` (m) ; 0 = sans.
    pub brume_m: Option<f32>,
    /// Flux d'un lampadaire (lm).
    pub lampe_lm: Option<f32>,
}

impl Reglages {
    pub fn new(ambiance: Ambiance) -> Self {
        Self {
            ambiance,
            soleil: None,
            aerosols: None,
            ev100: None,
            brume_m: None,
            lampe_lm: None,
        }
    }

    fn ev100(&self) -> f32 {
        self.ev100.unwrap_or(match self.ambiance {
            // Plein soleil filtré par l'atmosphère : ≈ 100 klx.
            Ambiance::Soleil => 14.5,
            // Soleil bas : 10 à 30 klx sur les faces éclairées (valeur des scènes `aube` et `ville`).
            Ambiance::Coucher => 12.0,
            Ambiance::MatinBrume => 12.5,
            // Place peu éclairée (4 lampadaires) : EV 2,5 (avec 4, valeur des rues `s2` et `ny`, image noire).
            Ambiance::NuitPluie => 2.5,
        })
    }

    fn soleil(&self) -> [f32; 2] {
        self.soleil.unwrap_or(match self.ambiance {
            Ambiance::Soleil => [55.0, 200.0],
            Ambiance::Coucher => [4.0, 255.0],
            Ambiance::MatinBrume => [7.0, 105.0],
            Ambiance::NuitPluie => [-20.0, 0.0],
        })
    }

    fn aerosols(&self) -> f32 {
        self.aerosols.unwrap_or(match self.ambiance {
            Ambiance::Soleil => 8.0,
            Ambiance::Coucher => 15.0,
            Ambiance::MatinBrume => brume::AEROSOLS_MAX,
            Ambiance::NuitPluie => 10.0,
        })
    }

    fn brume_m(&self) -> f32 {
        // Sans `DistanceFog` par défaut : en vue large, il donne un défaut à l'horizon (montagnes inversées, liseré
        // coloré, essai du 2026-12-11) ; l'atmosphère seule donne une brume propre.
        self.brume_m.unwrap_or(0.0)
    }

    fn lampe_lm(&self) -> f32 {
        // Lanterne de parc à LED (≈ 50 W) : ≈ 6 000 lm (3 000 laissaient la place noire).
        self.lampe_lm.unwrap_or(6000.0)
    }

    /// Texte des réglages pour le relevé (liste de la vitrine).
    pub fn resume(&self) -> String {
        let [h, az] = self.soleil();
        format!(
            "ambiance {} : EV100 {}, soleil {h}° azimut {az}°, aérosols × {} (visibilité {:.0} m), DistanceFog {} m, \
             lampadaire {} lm",
            self.ambiance.nom(),
            self.ev100(),
            self.aerosols(),
            brume::visibilite(self.aerosols()),
            self.brume_m(),
            self.lampe_lm()
        )
    }
}

/// Composants de caméra de l'ambiance (remplacent l'exposition et le brouillard de `voir_monde`).
pub fn camera(camera: &mut EntityCommands, r: &Reglages) {
    camera.insert((
        Hdr,
        Tonemapping::TonyMcMapface,
        Bloom::NATURAL,
        Exposure { ev100: r.ev100() },
        Projection::Perspective(PerspectiveProjection {
            near: 0.1,
            far: 20_000.0,
            ..default()
        }),
        // Voit aussi ce que la sonde de reflet ne capture pas.
        couches_camera(),
    ));
    if r.ambiance == Ambiance::NuitPluie {
        camera.insert((
            // Piège A1 : couleur mélangée APRÈS l'exposition (valeur d'affichage) : sous ≈ 0,01 la nuit.
            DistanceFog {
                color: Color::srgb(0.005, 0.0055, 0.007),
                falloff: FogFalloff::Exponential { density: 0.003 },
                ..default()
            },
            EclaboussuresPluie,
        ));
        return;
    }
    let brume_m = r.brume_m();
    camera.insert((
        // Tranches de la perspective aérienne plus fines quand l'air est chargé (brume proche visible).
        AtmosphereSettings {
            aerial_view_lut_max_distance: if brume_m > 0.0 { 4_000.0 } else { 12_000.0 },
            ..default()
        },
        AtmosphereEnvironmentMapLight::default(),
    ));
    if brume_m > 0.0 {
        camera.insert(DistanceFog {
            // Valeur d'affichage (piège A1) : gris clair du ciel du matin, doré vers le soleil.
            color: Color::srgb(0.60, 0.63, 0.67),
            directional_light_color: Color::srgb(1.0, 0.82, 0.55),
            directional_light_exponent: 12.0,
            falloff: FogFalloff::from_visibility(brume_m),
        });
    }
}

/// Ciel, soleil (ou lune), lumière ambiante. `portee` : distance des ombres du soleil (m).
pub fn ciel(commandes: &mut Commands, milieux: &mut Assets<ScatteringMedium>, r: &Reglages, portee: f32) {
    if r.ambiance == Ambiance::NuitPluie {
        commandes.insert_resource(ClearColor(Color::srgb(0.012, 0.013, 0.020)));
        // Halo de la ville sous les nuages : faible, un peu orangé (scène `s2`).
        commandes.insert_resource(GlobalAmbientLight {
            color: Color::srgb(1.0, 0.85, 0.7),
            brightness: 1.0,
            ..default()
        });
        commandes.spawn((
            Name::new("Lune derrière les nuages"),
            DirectionalLight {
                illuminance: 0.05,
                color: Color::srgb(0.7, 0.75, 0.9),
                ..default()
            },
            Transform::from_xyz(0.3, 1.0, 0.2).looking_at(Vec3::ZERO, Vec3::Y),
        ));
        return;
    }
    // Le ciel éclaire par la lumière d'environnement de l'atmosphère, pas par une ambiante fixe.
    commandes.insert_resource(GlobalAmbientLight::NONE);
    commandes.insert_resource(ClearColor(Color::BLACK));
    commandes.spawn((
        Name::new("Atmosphère"),
        Atmosphere::earth(milieux.add(brume::milieu_terre(r.aerosols()))),
    ));
    let [h, az] = r.soleil();
    commandes.spawn((
        Name::new("Soleil"),
        DirectionalLight {
            // Soleil hors atmosphère : l'atmosphère le filtre.
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        SunDisk::EARTH,
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            first_cascade_far_bound: (portee * 0.08).max(20.0),
            maximum_distance: portee,
            ..default()
        }
        .build(),
        Transform::from_rotation(brume::orientation_soleil(h, az)),
    ));
}

/// Point lumineux d'un modèle de lampadaire, dans le repère du modèle (m) : centre du maillage émissif
/// `Lamp_Light` du `.glb`. `None` : modèle sans réglage (pas de lumière posée).
fn foyer_lampadaire(modele: &str) -> Option<Vec3> {
    match modele {
        // `StreetLamp_Park4m.glb` : `Lamp_Light` de 3,60 à 3,80 m, au centre du fût.
        "street_lamp_park4m" => Some(Vec3::new(0.0, 3.7, 0.0)),
        _ => None,
    }
}

/// Nuit : une lumière par lampadaire du décor à moins de `rayon` m de `centre`. Renvoie (posées, sans réglage).
pub fn lampadaires(
    commandes: &mut Commands,
    monde: &Monde,
    r: &Reglages,
    centre: [f64; 2],
    rayon: f64,
) -> (usize, usize) {
    if r.ambiance != Ambiance::NuitPluie {
        return (0, 0);
    }
    let (mut posees, mut sans_reglage) = (0, 0);
    for objet in monde.decor().values() {
        if !objet.modele.starts_with("street_lamp") {
            continue;
        }
        let [x, z] = objet.position;
        if (x - centre[0]).hypot(z - centre[1]) > rayon {
            continue;
        }
        let Some(foyer) = foyer_lampadaire(&objet.modele) else {
            sans_reglage += 1;
            continue;
        };
        let sol = monde.hauteur(objet.position) + objet.decalage_y_m;
        let rotation = Quat::from_rotation_y((objet.cap_deg as f32).to_radians());
        let p = Vec3::new(x as f32, sol as f32, z as f32) + rotation * (foyer * objet.echelle as f32);
        commandes.spawn((
            Name::new(format!("Lampadaire {}", objet.modele)),
            PointLight {
                // `PointLight::intensity` est un flux (lm) émis dans toutes les directions.
                intensity: r.lampe_lm(),
                range: 30.0,
                radius: 0.07,
                color: Color::srgb(1.0, 0.78, 0.52),
                // Foyer dans le verre de la lanterne : avec des ombres, le verre masquerait la lumière.
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(p),
        ));
        posees += 1;
    }
    (posees, sans_reglage)
}

/// Nuit : sonde de reflet sur la cible (boîte `taille` m, sol compris), pour la chaussée mouillée.
pub fn sonde(commandes: &mut Commands, r: &Reglages, cible: Vec3, taille: Vec3) {
    if r.ambiance != Ambiance::NuitPluie {
        return;
    }
    commandes.spawn((
        Name::new("Sonde de reflet de la vitrine"),
        SondeReflet {
            ev100: r.ev100(),
            portee: 600.0,
            ..default()
        },
        Transform::from_translation(cible + Vec3::Y * (taille.y * 0.5 - 2.0)).with_scale(taille),
    ));
}

/// Nuit : pluie tout de suite (sans transition).
pub fn pluie(mut meteo: MessageWriter<ChangerMeteo>) {
    meteo.write(ChangerMeteo {
        cible: PresetMeteo::Pluie.etat(),
        duree_s: 0.0,
    });
}

/// Nuit : sol déjà détrempé, flaques à moitié pleines (la pluie de la vitrine ne dure que quelques secondes).
pub fn sol_mouille(surfaces: Option<ResMut<SurfacesMeteo>>) {
    if let Some(mut s) = surfaces {
        s.mouillage = 1.0;
        s.flaques = s.flaques.max(0.6);
    }
}

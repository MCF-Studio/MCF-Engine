//! Lueur de la ville (C-2026-12-19-E10, étape 2, `mcf/docs/ambiance.md` § « Étape 5, partie 2 ») : halo orangé
//! au-dessus des quartiers éclairés, vu de loin, sur l'horizon et le ciel.
//!
//! Les zones viennent du **bâti de la carte** (déjà lu et validé par `mcf_carte`), pas d'un nouveau fichier :
//! [`zones_depuis_bati`] range les bâtiments dans une grille de [`CASE_M`] et garde une zone par case dont la
//! surface de plancher dépasse [`SEUIL_PLANCHER_M2`]. Calcul pur, sans rendu : l'éditeur et le jeu l'appellent au
//! chargement et à chaque révision du bâti, jamais à chaque image.
//!
//! Le bâti reste une entrée non fiable : nombres non finis ignorés, coordonnées bornées à [`COORD_MAX_M`], surface
//! d'un bâtiment bornée à [`PLANCHER_MAX_M2`], au plus [`ZONES_MAX`] zones (les plus fortes gardées). Par image,
//! au plus [`DESSINEES_MAX`] zones dessinées ([`zones_a_dessiner`], demande de Boss : ville dense).

use bevy::math::{Vec2, Vec3};

/// Côté d'une case de la grille (m).
pub const CASE_M: f32 = 400.0;
/// Coordonnées horizontales et altitude acceptées (± m) : la carte fait 32 km de côté.
pub const COORD_MAX_M: f32 = 20_000.0;
/// Surface de plancher maximale comptée pour un seul bâtiment (m²) : un bâtiment faux ne fait pas une ville.
pub const PLANCHER_MAX_M2: f32 = 500_000.0;
/// Surface de plancher minimale d'une case pour porter une zone (m²) : ≈ un pâté de petits immeubles.
pub const SEUIL_PLANCHER_M2: f32 = 20_000.0;
/// Surface de plancher d'une case pour une force de 1 (m²) : centre dense (≈ 1,9 fois la surface de la case).
pub const PLANCHER_PLEIN_M2: f32 = 300_000.0;
/// Nombre maximal de zones gardées sur toute la carte.
pub const ZONES_MAX: usize = 2_048;
/// Nombre maximal de zones dessinées par image.
pub const DESSINEES_MAX: usize = 256;
/// Rayon horizontal d'une zone (m), de la force 0 à la force 1. Plus grand que la demi-case : les zones voisines se
/// recouvrent et le halo n'a pas de bord de grille.
pub const RAYON_M: (f32, f32) = (300.0, 600.0);
/// Bornes du rayon (m), quelle que soit la formule.
pub const RAYON_BORNES_M: (f32, f32) = (200.0, 800.0);
/// Hauteur d'une zone au-dessus du sol (m), de la force 0 à la force 1.
pub const HAUTEUR_M: (f32, f32) = (250.0, 600.0);

/// Un bâtiment vu par la lueur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointBati {
    /// Centre de l'empreinte (x, z monde, m).
    pub centre: Vec2,
    /// Altitude du sol au pied du bâtiment (m).
    pub sol: f32,
    /// Surface de plancher (aire de l'empreinte × niveaux, m²).
    pub plancher_m2: f32,
}

/// Une zone de lueur : ellipsoïde aplati posé au sol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneLueur {
    /// Centre au sol (m) : barycentre des bâtiments de la case, pondéré par leur plancher.
    pub centre: Vec3,
    /// Demi-axe horizontal (m).
    pub rayon: f32,
    /// Demi-axe vertical (m).
    pub hauteur: f32,
    /// Force dans [0, 1].
    pub force: f32,
}

#[derive(Default, Clone, Copy)]
struct Cumul {
    plancher: f64,
    x: f64,
    z: f64,
    sol: f64,
}

fn valide(p: &PointBati) -> bool {
    p.centre.is_finite()
        && p.sol.is_finite()
        && p.plancher_m2.is_finite()
        && p.plancher_m2 > 0.0
        && p.centre.x.abs() <= COORD_MAX_M
        && p.centre.y.abs() <= COORD_MAX_M
        && p.sol.abs() <= COORD_MAX_M
}

/// Zones de lueur depuis le bâti. Sortie triée par force décroissante (puis par case : ordre stable, le même
/// sur toutes les machines), au plus [`ZONES_MAX`] zones.
pub fn zones_depuis_bati(points: impl IntoIterator<Item = PointBati>) -> Vec<ZoneLueur> {
    // Coordonnées bornées : au plus 100 × 100 cases, un tableau fixe suffit (pas de table de hachage).
    const COTE: usize = (2.0 * COORD_MAX_M / CASE_M) as usize + 1;
    let mut cases = vec![Cumul::default(); COTE * COTE];
    for p in points.into_iter().filter(valide) {
        let i = (((p.centre.x + COORD_MAX_M) / CASE_M) as usize).min(COTE - 1);
        let j = (((p.centre.y + COORD_MAX_M) / CASE_M) as usize).min(COTE - 1);
        let w = f64::from(p.plancher_m2.min(PLANCHER_MAX_M2));
        let c = &mut cases[j * COTE + i];
        c.plancher += w;
        c.x += w * f64::from(p.centre.x);
        c.z += w * f64::from(p.centre.y);
        c.sol += w * f64::from(p.sol);
    }
    let mut zones: Vec<(usize, ZoneLueur)> = cases
        .iter()
        .enumerate()
        .filter(|(_, c)| c.plancher >= f64::from(SEUIL_PLANCHER_M2))
        .map(|(k, c)| {
            let force = ((c.plancher / f64::from(PLANCHER_PLEIN_M2)) as f32).clamp(0.0, 1.0);
            let centre = Vec3::new(
                (c.x / c.plancher) as f32,
                (c.sol / c.plancher) as f32,
                (c.z / c.plancher) as f32,
            );
            let rayon =
                (RAYON_M.0 + (RAYON_M.1 - RAYON_M.0) * force).clamp(RAYON_BORNES_M.0, RAYON_BORNES_M.1);
            let hauteur = HAUTEUR_M.0 + (HAUTEUR_M.1 - HAUTEUR_M.0) * force;
            (
                k,
                ZoneLueur {
                    centre,
                    rayon,
                    hauteur,
                    force,
                },
            )
        })
        .collect();
    zones.sort_by(|a, b| b.1.force.total_cmp(&a.1.force).then(a.0.cmp(&b.0)));
    zones.truncate(ZONES_MAX);
    zones.into_iter().map(|(_, z)| z).collect()
}

/// Indices des zones à dessiner cette image, au plus `max` (borné à [`DESSINEES_MAX`]) : celles de plus grand
/// poids `force × rayon / distance` (une grosse ville lointaine passe avant un petit quartier proche, mais un
/// quartier très proche passe avant une ville à l'horizon). Caméra non finie : aucune zone.
pub fn zones_a_dessiner(zones: &[ZoneLueur], camera: Vec3, max: usize) -> Vec<usize> {
    let max = max.min(DESSINEES_MAX);
    if !camera.is_finite() || max == 0 {
        return Vec::new();
    }
    let mut poids: Vec<(f32, usize)> = zones
        .iter()
        .enumerate()
        .map(|(i, z)| {
            let d = camera.distance(z.centre).max(z.rayon);
            (z.force * z.rayon / d, i)
        })
        .collect();
    if poids.len() > max {
        poids.select_nth_unstable_by(max - 1, |a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        poids.truncate(max);
    }
    let mut indices: Vec<usize> = poids.into_iter().map(|(_, i)| i).collect();
    indices.sort_unstable();
    indices
}

/// Couleur de la lueur (linéaire) : lampes au sodium vues à travers l'air, ≈ 2 200 K, plus saturée que le corps
/// noir (même choix que [`crate::fenetres::COULEURS_K`]). Passée au shader en uniforme.
pub const COULEUR_LUEUR: [f32; 3] = [1.0, 0.42, 0.12];

/// Allumage de la lueur dans [0, 1] à l'`heure` locale avec le soleil à `hauteur_soleil_deg`. Moitié éclairage
/// public (plein dès la nuit tombée), moitié fenêtres ([`crate::fenetres::part_allumee`], rapportée à son
/// maximum de 21 h). Nul de jour. Entrée non finie → 0.
pub fn allumage_lueur(heure: f32, hauteur_soleil_deg: f32) -> f32 {
    use crate::fenetres::{SOLEIL_JOUR_DEG, SOLEIL_NUIT_DEG, part_allumee};
    if !heure.is_finite() || !hauteur_soleil_deg.is_finite() {
        return 0.0;
    }
    let obscurite =
        ((SOLEIL_JOUR_DEG - hauteur_soleil_deg) / (SOLEIL_JOUR_DEG - SOLEIL_NUIT_DEG)).clamp(0.0, 1.0);
    let fenetres = (part_allumee(heure, hauteur_soleil_deg) / PART_FENETRES_PLEINE).min(1.0);
    (0.5 * obscurite + 0.5 * fenetres).clamp(0.0, 1.0)
}

/// Part des fenêtres allumées à 21 h (maximum du profil de [`crate::fenetres::part_allumee`]).
const PART_FENETRES_PLEINE: f32 = 0.35;

#[cfg(feature = "rendu")]
pub use rendu::{AllumageLueur, MateriauLueur, OeilLueur, ReglagesLueur, ZoneLueurPosee, ZonesLueur};

#[cfg(feature = "rendu")]
pub(crate) use rendu::construire;

#[cfg(feature = "rendu")]
mod rendu {
    use super::*;
    use bevy::asset::{embedded_asset, embedded_path};
    use bevy::camera::visibility::RenderLayers;
    use bevy::light::{NotShadowCaster, NotShadowReceiver};
    use bevy::mesh::{MeshTag, MeshVertexBufferLayoutRef};
    use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
    use bevy::prelude::*;
    use bevy::render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    };
    use bevy::shader::ShaderRef;

    /// Zones de lueur de la carte, données par l'éditeur ou le jeu ([`zones_depuis_bati`]) au chargement et à
    /// chaque révision du bâti. Un changement refait les entités (rare : jamais à chaque image).
    #[derive(Resource, Debug, Clone, Default, PartialEq)]
    pub struct ZonesLueur {
        /// Zones, au plus [`ZONES_MAX`] (les suivantes sont ignorées).
        pub zones: Vec<ZoneLueur>,
    }

    /// Réglages de la lueur.
    #[derive(Resource, Debug, Clone, PartialEq)]
    pub struct ReglagesLueur {
        /// Luminance d'une zone pleine (multiplie [`COULEUR_LUEUR`]).
        pub eclat: f32,
        /// Zones dessinées par image, au plus [`DESSINEES_MAX`].
        pub dessinees_max: usize,
        /// Écart minimal d'allumage pour réécrire le matériau.
        pub pas_allumage: f32,
        /// Déplacement de la caméra (m) qui refait le choix des zones dessinées.
        pub pas_camera_m: f32,
        /// Faux : aucune zone posée (mesure « avant » sur le même exe).
        pub actif: bool,
        /// Couches de rendu des zones (éditeur : la couche de la vue 3D seulement, jamais le Plan).
        pub couches: RenderLayers,
    }

    impl Default for ReglagesLueur {
        fn default() -> Self {
            Self {
                // Essai du 2026-12-19 (vue d'Alavak) : 0,4 à peine visible sur l'horizon, 1,2 dôme net et doux ;
                // Boss (étape 2b) : dôme trop petit vu à 2,5 km, éclat 1,5 à 2 demandé.
                eclat: 1.6,
                dessinees_max: DESSINEES_MAX,
                pas_allumage: 0.005,
                pas_camera_m: 50.0,
                actif: true,
                couches: RenderLayers::default(),
            }
        }
    }

    impl ReglagesLueur {
        /// Réglages par défaut, puis variables d'essai (PC de développement, mesures) : `MCF_LUEUR=0` coupe la
        /// lueur ; `MCF_LUEUR_ECLAT` remplace l'éclat (nombre fini dans [0, 100]). Valeur refusée : ignorée.
        pub fn depuis_env() -> Self {
            let mut r = Self::default();
            if std::env::var("MCF_LUEUR").is_ok_and(|v| v.trim() == "0") {
                r.actif = false;
            }
            if let Ok(v) = std::env::var("MCF_LUEUR_ECLAT") {
                match v.trim().parse::<f32>() {
                    Ok(e) if e.is_finite() && (0.0..=100.0).contains(&e) => r.eclat = e,
                    _ => warn!("MCF_LUEUR_ECLAT refusée (nombre fini dans [0, 100] attendu)"),
                }
            }
            r
        }
    }

    /// Allumage courant de la lueur (0..1, heure du monde), écrit par le système qui règle le matériau. Lu par
    /// le pont vers les nuages (`mcf_monde::rendu::lueur`, étape 2b).
    #[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
    pub struct AllumageLueur(pub f32);

    /// Caméra qui regarde la lueur : le choix des zones dessinées ([`zones_a_dessiner`]) se fait autour d'elle.
    /// Sans elle, aucune zone n'est dessinée. Une seule par monde (la première trouvée sert).
    #[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct OeilLueur;

    /// Entité d'une zone posée (numéro dans [`ZonesLueur::zones`]).
    #[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ZoneLueurPosee(pub usize);

    #[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
    struct UniformesLueur {
        /// Couleur × éclat × allumage (rgb), inutilisé (a).
        couleur: Vec4,
    }

    /// Matériau de la lueur (shader `lueur.wesl`) : additif, non éclairé, deux faces (avant dehors, arrière
    /// dedans), sans écriture de profondeur.
    #[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
    pub struct MateriauLueur {
        #[uniform(0)]
        uniformes: UniformesLueur,
    }

    impl Material for MateriauLueur {
        fn vertex_shader() -> ShaderRef {
            chemin_shader()
        }

        fn fragment_shader() -> ShaderRef {
            chemin_shader()
        }

        fn alpha_mode(&self) -> AlphaMode {
            // Sortie d'opacité nulle : la couleur s'ajoute à la scène.
            AlphaMode::Premultiplied
        }

        fn enable_prepass() -> bool {
            false
        }

        fn enable_shadows() -> bool {
            false
        }

        fn specialize(
            _pipeline: &MaterialPipeline,
            descriptor: &mut RenderPipelineDescriptor,
            layout: &MeshVertexBufferLayoutRef,
            _key: MaterialPipelineKey<Self>,
        ) -> Result<(), SpecializedMeshPipelineError> {
            descriptor.vertex.buffers = vec![
                layout
                    .0
                    .get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?,
            ];
            // Deux faces (étape 2b) : dehors, le shader garde les faces avant (une face arrière seule laissait un
            // bord dur sur la côte, essai du 2026-12-19) ; caméra dedans (au sol dans la ville), il garde les faces
            // arrière pour une faible lueur près de l'horizon.
            descriptor.primitive.cull_mode = None;
            if let Some(profondeur) = descriptor.depth_stencil.as_mut() {
                profondeur.depth_write_enabled = Some(false);
            }
            Ok(())
        }
    }

    fn chemin_shader() -> ShaderRef {
        ShaderRef::Path(
            bevy::asset::AssetPath::from_path_buf(embedded_path!("lueur.wesl")).with_source("embedded"),
        )
    }

    /// Maillage et matériau partagés par toutes les zones, état écrit.
    #[derive(Resource, Debug)]
    struct PorteurLueur {
        maillage: Handle<Mesh>,
        materiau: Handle<MateriauLueur>,
        /// Dernier allumage écrit dans le matériau.
        allumage: f32,
        /// Position de la caméra au dernier choix des zones dessinées.
        camera: Option<Vec3>,
    }

    pub(crate) fn construire(app: &mut App) {
        embedded_asset!(app, "lueur.wesl");
        app.add_plugins(MaterialPlugin::<MateriauLueur>::default())
            .insert_resource(ReglagesLueur::depuis_env())
            .init_resource::<ZonesLueur>()
            .init_resource::<AllumageLueur>()
            .init_resource::<crate::cycle::ReglagesCycle>()
            .add_systems(Startup, preparer)
            .add_systems(Update, (poser_zones, allumer, choisir_dessinees).chain());
    }

    fn preparer(
        mut commandes: Commands,
        mut maillages: ResMut<Assets<Mesh>>,
        mut materiaux: ResMut<Assets<MateriauLueur>>,
    ) {
        commandes.insert_resource(PorteurLueur {
            maillage: maillages.add(Sphere::new(1.0).mesh().ico(3).expect("ico(3) valide")),
            materiau: materiaux.add(MateriauLueur {
                uniformes: UniformesLueur { couleur: Vec4::ZERO },
            }),
            allumage: 0.0,
            camera: None,
        });
    }

    /// Refait les entités quand les zones ou les réglages changent.
    fn poser_zones(
        mut commandes: Commands,
        zones: Res<ZonesLueur>,
        reglages: Res<ReglagesLueur>,
        porteur: Option<ResMut<PorteurLueur>>,
        posees: Query<Entity, With<ZoneLueurPosee>>,
    ) {
        let Some(mut porteur) = porteur else {
            return;
        };
        if !zones.is_changed() && !reglages.is_changed() {
            return;
        }
        for e in &posees {
            commandes.entity(e).despawn();
        }
        porteur.camera = None;
        if !reglages.actif {
            return;
        }
        for (i, z) in zones.zones.iter().take(ZONES_MAX).enumerate() {
            // Zone déjà bornée par `zones_depuis_bati` ; bornée encore ici (la ressource est publique).
            if !z.centre.is_finite() || !z.force.is_finite() || !z.rayon.is_finite() || !z.hauteur.is_finite()
            {
                continue;
            }
            let rayon = z.rayon.clamp(RAYON_BORNES_M.0, RAYON_BORNES_M.1);
            let hauteur = z.hauteur.clamp(HAUTEUR_M.0, HAUTEUR_M.1);
            let force = z.force.clamp(0.0, 1.0);
            commandes.spawn((
                Name::new("Lueur de la ville"),
                ZoneLueurPosee(i),
                Mesh3d(porteur.maillage.clone()),
                MeshMaterial3d(porteur.materiau.clone()),
                MeshTag::new((force * 1000.0).round() as u32),
                Transform::from_translation(z.centre).with_scale(Vec3::new(rayon, hauteur, rayon)),
                Visibility::Hidden,
                reglages.couches.clone(),
                NotShadowCaster,
                NotShadowReceiver,
            ));
        }
    }

    /// Écrit l'allumage (heure du monde) dans le matériau quand il change assez.
    fn allumer(
        heure: Option<Res<crate::cycle::HeureDuMonde>>,
        cycle: Res<crate::cycle::ReglagesCycle>,
        reglages: Res<ReglagesLueur>,
        porteur: Option<ResMut<PorteurLueur>>,
        mut materiaux: ResMut<Assets<MateriauLueur>>,
        mut etat: ResMut<AllumageLueur>,
    ) {
        let Some(mut porteur) = porteur else {
            return;
        };
        // Sans heure du monde : scène à lumière fixe, lueur éteinte.
        let allumage = heure.map_or(0.0, |h| {
            let h = (*h).normalisee();
            let astres = crate::cycle::calculer(&h, &cycle);
            allumage_lueur(h.heure, astres.soleil.hauteur_deg)
        });
        let ecart = (allumage - porteur.allumage).abs();
        if ecart < reglages.pas_allumage.max(0.0) && !(allumage == 0.0 && porteur.allumage != 0.0) {
            return;
        }
        // Premier passage (0 → 0) : rien à écrire.
        if ecart == 0.0 {
            return;
        }
        porteur.allumage = allumage;
        porteur.camera = None;
        etat.0 = if reglages.actif { allumage } else { 0.0 };
        let eclat = if reglages.eclat.is_finite() {
            reglages.eclat.clamp(0.0, 100.0)
        } else {
            0.0
        };
        let c = Vec3::from_array(COULEUR_LUEUR) * eclat * allumage;
        if let Some(mut m) = materiaux.get_mut(&porteur.materiau) {
            m.uniformes.couleur = c.extend(0.0);
        }
    }

    /// Montre au plus `dessinees_max` zones ([`zones_a_dessiner`]) ; aucune de jour. Refait seulement quand la
    /// caméra a bougé de `pas_camera_m`, ou après un changement de zones ou d'allumage.
    fn choisir_dessinees(
        reglages: Res<ReglagesLueur>,
        porteur: Option<ResMut<PorteurLueur>>,
        oeil: Query<&GlobalTransform, With<OeilLueur>>,
        mut posees: Query<(&Transform, &MeshTag, &mut Visibility), With<ZoneLueurPosee>>,
        mut tampon: Local<Vec<ZoneLueur>>,
    ) {
        let Some(mut porteur) = porteur else {
            return;
        };
        let Some(camera) = oeil.iter().next().map(GlobalTransform::translation) else {
            return;
        };
        if let Some(avant) = porteur.camera
            && avant.distance(camera) < reglages.pas_camera_m.max(0.0)
        {
            return;
        }
        porteur.camera = Some(camera);
        tampon.clear();
        for (t, tag, _) in &posees {
            tampon.push(ZoneLueur {
                centre: t.translation,
                rayon: t.scale.x,
                hauteur: t.scale.y,
                force: tag.value as f32 / 1000.0,
            });
        }
        let dessinees = if porteur.allumage > 0.0 {
            zones_a_dessiner(&tampon, camera, reglages.dessinees_max)
        } else {
            Vec::new()
        };
        // `dessinees` est trié : recherche binaire sur l'ordre de parcours de la requête.
        for (k, (_, _, mut vis)) in posees.iter_mut().enumerate() {
            let voulu = if dessinees.binary_search(&k).is_ok() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            vis.set_if_neq(voulu);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bati(x: f32, z: f32, plancher: f32) -> PointBati {
        PointBati {
            centre: Vec2::new(x, z),
            sol: 10.0,
            plancher_m2: plancher,
        }
    }

    /// Quartier : `n` immeubles de `plancher` m² autour de (x, z).
    fn quartier(x: f32, z: f32, n: usize, plancher: f32) -> Vec<PointBati> {
        (0..n)
            .map(|k| bati(x + (k % 10) as f32 * 15.0, z + (k / 10) as f32 * 15.0, plancher))
            .collect()
    }

    #[test]
    fn vide_et_quartier_maigre_sans_zone() {
        assert!(zones_depuis_bati(Vec::new()).is_empty());
        // 5 maisons de 150 m² : sous le seuil.
        assert!(zones_depuis_bati(quartier(0.0, 0.0, 5, 150.0)).is_empty());
    }

    #[test]
    fn centre_dense_force_pleine_et_barycentre() {
        let zones = zones_depuis_bati(quartier(100.0, 100.0, 60, 6_000.0));
        assert_eq!(zones.len(), 1);
        let z = zones[0];
        assert_eq!(z.force, 1.0);
        assert_eq!(z.rayon, RAYON_M.1);
        assert_eq!(z.hauteur, HAUTEUR_M.1);
        assert!((z.centre.y - 10.0).abs() < 1e-3);
        // Barycentre : x de 100 à 235, z de 100 à 175.
        assert!((z.centre.x - 167.5).abs() < 1e-2, "{z:?}");
        assert!((z.centre.z - 137.5).abs() < 1e-2, "{z:?}");
    }

    #[test]
    fn force_proportionnelle_et_tri() {
        let mut points = quartier(-5_000.0, 0.0, 10, 3_000.0); // 30 000 m² : force 0,1
        points.extend(quartier(5_000.0, 0.0, 10, 15_000.0)); // 150 000 m² : force 0,5
        let zones = zones_depuis_bati(points);
        assert_eq!(zones.len(), 2);
        assert!((zones[0].force - 0.5).abs() < 1e-4);
        assert!((zones[1].force - 0.1).abs() < 1e-4);
        assert!(zones[0].centre.x > 0.0);
        for z in &zones {
            assert!((RAYON_BORNES_M.0..=RAYON_BORNES_M.1).contains(&z.rayon));
            assert!((HAUTEUR_M.0..=HAUTEUR_M.1).contains(&z.hauteur));
        }
    }

    #[test]
    fn entrees_folles_ignorees_ou_bornees() {
        let mut points = vec![
            PointBati {
                centre: Vec2::new(f32::NAN, 0.0),
                sol: 0.0,
                plancher_m2: 1e6,
            },
            PointBati {
                centre: Vec2::new(0.0, 0.0),
                sol: f32::INFINITY,
                plancher_m2: 1e6,
            },
            PointBati {
                centre: Vec2::new(0.0, 0.0),
                sol: 0.0,
                plancher_m2: f32::NAN,
            },
            PointBati {
                centre: Vec2::new(0.0, 0.0),
                sol: 0.0,
                plancher_m2: -1e6,
            },
            PointBati {
                centre: Vec2::new(1e9, 0.0),
                sol: 0.0,
                plancher_m2: 1e6,
            },
            PointBati {
                centre: Vec2::new(0.0, -20_001.0),
                sol: 0.0,
                plancher_m2: 1e6,
            },
            PointBati {
                centre: Vec2::new(0.0, 0.0),
                sol: 1e7,
                plancher_m2: 1e6,
            },
        ];
        assert!(zones_depuis_bati(points.clone()).is_empty());
        // Un seul bâtiment énorme : borné à PLANCHER_MAX_M2, donc force pleine mais pas plus.
        points.push(bati(0.0, 0.0, f32::MAX));
        let zones = zones_depuis_bati(points);
        assert_eq!(zones.len(), 1);
        assert_eq!(zones[0].force, 1.0);
        assert!(zones[0].centre.is_finite());
        // Bords exacts de la carte acceptés, sans débordement d'indice.
        let bords = [bati(20_000.0, 20_000.0, 1e5), bati(-20_000.0, -20_000.0, 1e5)];
        assert_eq!(zones_depuis_bati(bords).len(), 2);
    }

    #[test]
    fn plafond_des_zones_garde_les_plus_fortes() {
        // 100 × 100 cases toutes remplies : 10 000 zones candidates.
        let mut points = Vec::new();
        for j in 0..100 {
            for i in 0..100 {
                let plancher = if i == 7 && j == 9 {
                    400_000.0
                } else {
                    25_000.0 + (i + j) as f32
                };
                points.push(bati(
                    -19_800.0 + i as f32 * CASE_M,
                    -19_800.0 + j as f32 * CASE_M,
                    plancher,
                ));
            }
        }
        let zones = zones_depuis_bati(points.clone());
        assert_eq!(zones.len(), ZONES_MAX);
        assert_eq!(zones[0].force, 1.0);
        assert!(zones.windows(2).all(|w| w[0].force >= w[1].force));
        // Même entrée, même sortie (ordre stable).
        assert_eq!(zones, zones_depuis_bati(points));
    }

    #[test]
    fn dessin_borne_et_proche_avant_lointain() {
        let zone = |x: f32, force: f32| ZoneLueur {
            centre: Vec3::new(x, 0.0, 0.0),
            rayon: 400.0,
            hauteur: 200.0,
            force,
        };
        let zones: Vec<ZoneLueur> = (0..1_000).map(|k| zone(k as f32 * 400.0, 0.5)).collect();
        let vues = zones_a_dessiner(&zones, Vec3::ZERO, usize::MAX);
        assert_eq!(vues.len(), DESSINEES_MAX);
        // À force égale : les plus proches.
        assert_eq!(vues, (0..DESSINEES_MAX).collect::<Vec<_>>());
        // Une ville forte au loin passe avant un quartier faible proche.
        let deux = [zone(1_000.0, 0.05), zone(8_000.0, 1.0)];
        assert_eq!(zones_a_dessiner(&deux, Vec3::ZERO, 1), vec![1]);
        // Caméra folle ou maximum nul : rien.
        assert!(zones_a_dessiner(&zones, Vec3::NAN, 10).is_empty());
        assert!(zones_a_dessiner(&zones, Vec3::ZERO, 0).is_empty());
        // Moins de zones que le maximum : toutes.
        assert_eq!(zones_a_dessiner(&deux, Vec3::ZERO, 10), vec![0, 1]);
    }

    #[test]
    fn allumage_nul_de_jour_plein_le_soir() {
        assert_eq!(allumage_lueur(14.0, 50.0), 0.0);
        assert_eq!(allumage_lueur(f32::NAN, -20.0), 0.0);
        assert_eq!(allumage_lueur(21.0, f32::INFINITY), 0.0);
        assert!((allumage_lueur(21.0, -20.0) - 1.0).abs() < 1e-5);
        // 4 h : éclairage public plein, fenêtres presque éteintes.
        let nuit_tardive = allumage_lueur(4.0, -20.0);
        assert!((0.5..0.65).contains(&nuit_tardive), "{nuit_tardive}");
        // Crépuscule : entre les deux.
        let crepuscule = allumage_lueur(19.0, -1.0);
        assert!(crepuscule > 0.0 && crepuscule < allumage_lueur(19.0, -20.0));
    }
}

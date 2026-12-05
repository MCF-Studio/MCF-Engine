//! Particules maison, **provisoires** (chantier E-9, étape A2 de `mcf/docs/ambiance.md`) : fumée, poussière,
//! gerbes d'eau. Décision d'Engine (2026-12-05) : un système simple et borné tout de suite, comparé à
//! `bevy_hanabi` plus tard si les mesures l'exigent.
//!
//! - Réserve bornée ([`ReserveParticules`]) : au plus [`PLAFOND_GLOBAL`] particules vivantes, toutes sources
//!   confondues ; une émission au-delà du plafond est refusée (comptée dans [`ReserveParticules::refusees`]).
//!   Mémoire réservée une fois : aucune allocation par image.
//! - Simulation sur le CPU : vitesse, gravité, traînée vers le vent, durée de vie ; taille et opacité suivent la vie.
//! - Préréglages ([`Prereglage`]) : des **données** bornées ([`Prereglage::borne`]) : durée, taille, débit. Une carte
//!   ou un mod ne peut pas dépasser ces bornes ni le plafond global ; aucun shader ne vient d'une donnée.
//! - Rendu (feature `rendu`) : un quad face caméra par particule, déplié dans le shader de sommets ; tous les quads
//!   d'un même matériau dans un seul maillage réécrit à chaque image : **un seul draw par matériau**. Pas
//!   d'instanciation GPU au sens strict (choix provisoire, le plus court à écrire et à mesurer). Tri du plus loin au
//!   plus proche (mélange prémultiplié correct). Particules douces si la caméra a un `DepthPrepass`. Éclairage
//!   simple : luminance du ciel et du soleil calculée sur le CPU (lumière directionnelle la plus forte et lumière
//!   ambiante globale), assombrie vers le bas de chaque bouffée.

use bevy::prelude::*;

/// Plafond global de particules vivantes (toutes sources).
pub const PLAFOND_GLOBAL: usize = 4096;
/// Nombre maximal de préréglages enregistrés.
pub const PREREGLAGES_MAX: usize = 64;
/// Particules émises au plus par appel à [`ReserveParticules::emettre`].
pub const EMISSION_MAX: u32 = 256;
/// Gravité terrestre (m/s²).
const G: f32 = 9.81;

/// Matériau de rendu d'une particule (un draw par matériau).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MateriauParticule {
    /// Bouffée douce (fumée, poussière, vapeur, gerbe d'eau fine), procédurale, mélange prémultiplié.
    #[default]
    Doux,
}

/// Réglages d'un type de particule. Toujours passer par [`Prereglage::borne`] (fait par
/// [`ReserveParticules::enregistrer`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prereglage {
    /// Durée de vie, tirée entre les deux valeurs (s). Bornes : 0,05 à 20 s.
    pub vie_s: [f32; 2],
    /// Taille (diamètre, m) à la naissance et à la fin de vie. Bornes : 0,01 à 20 m.
    pub taille_m: [f32; 2],
    /// Opacité à la naissance et à la fin de vie. Bornes : 0 à 1.
    pub opacite: [f32; 2],
    /// Part de la vie passée à apparaître (fondu d'entrée). Bornes : 0 à 0,5.
    pub apparition: f32,
    /// Gravité, en part de g : 1 tombe, 0 flotte, négatif monte (fumée chaude). Bornes : −1 à 1.
    pub gravite: f32,
    /// Traînée (1/s) : vitesse à laquelle la particule rejoint le vent. Bornes : 0 à 20.
    pub trainee: f32,
    /// Part du vent suivie. Bornes : 0 à 1,5.
    pub vent: f32,
    /// Dispersion de la vitesse initiale (m/s), ajoutée à la vitesse d'émission. Bornes : 0 à 30.
    pub dispersion_m_s: f32,
    /// Couleur (albédo linéaire), si l'émetteur n'en donne pas. Bornes : 0 à 1.
    pub couleur: [f32; 3],
    /// Matériau de rendu.
    pub materiau: MateriauParticule,
}

impl Default for Prereglage {
    /// Fumée blanche moyenne.
    fn default() -> Self {
        Self {
            vie_s: [2.0, 3.0],
            taille_m: [0.3, 2.0],
            opacite: [0.6, 0.0],
            apparition: 0.1,
            gravite: -0.02,
            trainee: 1.0,
            vent: 1.0,
            dispersion_m_s: 0.5,
            couleur: [0.8, 0.8, 0.8],
            materiau: MateriauParticule::Doux,
        }
    }
}

fn fini(v: f32, min: f32, max: f32, defaut: f32) -> f32 {
    if v.is_finite() { v.clamp(min, max) } else { defaut }
}

impl Prereglage {
    /// Copie dont chaque valeur est dans ses bornes (non fini → valeur par défaut).
    pub fn borne(&self) -> Self {
        let d = Self::default();
        let vie0 = fini(self.vie_s[0], 0.05, 20.0, d.vie_s[0]);
        let vie1 = fini(self.vie_s[1], vie0, 20.0, vie0);
        let c = |i: usize| fini(self.couleur[i], 0.0, 1.0, d.couleur[i]);
        Self {
            vie_s: [vie0, vie1],
            taille_m: [
                fini(self.taille_m[0], 0.01, 20.0, d.taille_m[0]),
                fini(self.taille_m[1], 0.01, 20.0, d.taille_m[1]),
            ],
            opacite: [
                fini(self.opacite[0], 0.0, 1.0, d.opacite[0]),
                fini(self.opacite[1], 0.0, 1.0, d.opacite[1]),
            ],
            apparition: fini(self.apparition, 0.0, 0.5, d.apparition),
            gravite: fini(self.gravite, -1.0, 1.0, d.gravite),
            trainee: fini(self.trainee, 0.0, 20.0, d.trainee),
            vent: fini(self.vent, 0.0, 1.5, d.vent),
            dispersion_m_s: fini(self.dispersion_m_s, 0.0, 30.0, d.dispersion_m_s),
            couleur: [c(0), c(1), c(2)],
            materiau: self.materiau,
        }
    }

    /// Taille (m) et opacité à la vie normalisée `t` (0 = naissance, 1 = fin).
    pub fn aspect(&self, t: f32) -> (f32, f32) {
        let t = t.clamp(0.0, 1.0);
        let taille = self.taille_m[0] + (self.taille_m[1] - self.taille_m[0]) * t;
        let entree = if self.apparition > 0.0 {
            (t / self.apparition).min(1.0)
        } else {
            1.0
        };
        let opacite = (self.opacite[0] + (self.opacite[1] - self.opacite[0]) * t) * entree;
        (taille, opacite)
    }
}

/// Identifiant d'un préréglage enregistré.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IdPrereglage(u16);

/// Une particule vivante.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particule {
    /// Position (monde, m).
    pub position: Vec3,
    /// Vitesse (m/s).
    pub vitesse: Vec3,
    /// Âge (s).
    pub age: f32,
    /// Durée de vie (s).
    pub vie: f32,
    /// Couleur (albédo linéaire).
    pub couleur: [f32; 3],
    /// Tirage dans [0, 1[ : forme et rotation de la bouffée.
    pub graine: f32,
    /// Préréglage.
    pub prereglage: IdPrereglage,
}

/// Réserve de particules, bornée par [`PLAFOND_GLOBAL`] (et un plafond de qualité plus bas si voulu).
#[derive(Resource, Debug, Clone)]
pub struct ReserveParticules {
    particules: Vec<Particule>,
    prereglages: Vec<Prereglage>,
    plafond: usize,
    alea: u32,
    /// Particules refusées depuis le début (réserve pleine) : diagnostic.
    pub refusees: u64,
}

impl Default for ReserveParticules {
    fn default() -> Self {
        Self::new(PLAFOND_GLOBAL)
    }
}

impl ReserveParticules {
    /// Réserve d'au plus `plafond` particules (borné à [`PLAFOND_GLOBAL`]). Mémoire réservée ici, une fois.
    pub fn new(plafond: usize) -> Self {
        Self {
            particules: Vec::with_capacity(PLAFOND_GLOBAL),
            prereglages: Vec::with_capacity(PREREGLAGES_MAX),
            plafond: plafond.min(PLAFOND_GLOBAL),
            alea: 0x2545_f491,
            refusees: 0,
        }
    }

    /// Plafond actuel.
    pub fn plafond(&self) -> usize {
        self.plafond
    }

    /// Change le plafond (niveau de qualité), borné à [`PLAFOND_GLOBAL`] ; les particules en trop disparaissent.
    pub fn regler_plafond(&mut self, plafond: usize) {
        self.plafond = plafond.min(PLAFOND_GLOBAL);
        self.particules.truncate(self.plafond);
    }

    /// Enregistre un préréglage (borné). `None` si [`PREREGLAGES_MAX`] est atteint.
    pub fn enregistrer(&mut self, p: Prereglage) -> Option<IdPrereglage> {
        if self.prereglages.len() >= PREREGLAGES_MAX {
            return None;
        }
        self.prereglages.push(p.borne());
        Some(IdPrereglage((self.prereglages.len() - 1) as u16))
    }

    /// Préréglage enregistré.
    pub fn prereglage(&self, id: IdPrereglage) -> Option<&Prereglage> {
        self.prereglages.get(usize::from(id.0))
    }

    /// Particules vivantes.
    pub fn particules(&self) -> &[Particule] {
        &self.particules
    }

    /// Nombre de particules vivantes.
    pub fn len(&self) -> usize {
        self.particules.len()
    }

    /// Aucune particule vivante.
    pub fn is_empty(&self) -> bool {
        self.particules.is_empty()
    }

    /// Retire toutes les particules.
    pub fn vider(&mut self) {
        self.particules.clear();
    }

    /// Tirage dans [0, 1[ (xorshift 32 bits, déterministe).
    fn tirage(&mut self) -> f32 {
        self.alea ^= self.alea << 13;
        self.alea ^= self.alea >> 17;
        self.alea ^= self.alea << 5;
        (self.alea >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Émet `nombre` particules (borné à [`EMISSION_MAX`]) du préréglage `id` en `position`, à la vitesse
    /// `vitesse` plus la dispersion du préréglage, dans une sphère de rayon `rayon` (m). `couleur` remplace celle
    /// du préréglage. Renvoie le nombre réellement émis (moins si la réserve est pleine).
    pub fn emettre(
        &mut self,
        id: IdPrereglage,
        position: Vec3,
        vitesse: Vec3,
        rayon: f32,
        couleur: Option<[f32; 3]>,
        nombre: u32,
    ) -> u32 {
        let Some(p) = self.prereglage(id).copied() else {
            return 0;
        };
        if !(position.is_finite() && vitesse.is_finite()) {
            return 0;
        }
        let rayon = fini(rayon, 0.0, 10.0, 0.0);
        let couleur = couleur.map_or(p.couleur, |c| c.map(|v| fini(v, 0.0, 1.0, 0.5)));
        let nombre = nombre.min(EMISSION_MAX);
        let mut emises = 0;
        for _ in 0..nombre {
            if self.particules.len() >= self.plafond {
                self.refusees += u64::from(nombre - emises);
                break;
            }
            let hasard = Vec3::new(self.tirage(), self.tirage(), self.tirage()) * 2.0 - Vec3::ONE;
            let vie = p.vie_s[0] + (p.vie_s[1] - p.vie_s[0]) * self.tirage();
            let graine = self.tirage();
            self.particules.push(Particule {
                position: position + hasard * rayon,
                vitesse: vitesse + hasard * p.dispersion_m_s,
                age: 0.0,
                vie,
                couleur,
                graine,
                prereglage: id,
            });
            emises += 1;
        }
        emises
    }

    /// Avance la simulation de `dt` secondes avec le vent `vent` (m/s, monde). Les particules mortes sont
    /// retirées (échange avec la dernière : pas d'allocation, ordre non conservé).
    pub fn avancer(&mut self, dt: f32, vent: Vec3) {
        if !(dt > 0.0 && dt.is_finite()) {
            return;
        }
        // Un pas très long (fenêtre déplacée, chargement) ne doit pas projeter les particules au loin.
        let dt = dt.min(0.1);
        let vent = if vent.is_finite() { vent } else { Vec3::ZERO };
        let mut i = 0;
        while i < self.particules.len() {
            let q = &mut self.particules[i];
            q.age += dt;
            if q.age >= q.vie {
                self.particules.swap_remove(i);
                continue;
            }
            let p = &self.prereglages[usize::from(q.prereglage.0)];
            // Traînée implicite : stable même pour une traînée forte et un pas long.
            let cible = vent * p.vent;
            let k = p.trainee * dt;
            q.vitesse = (q.vitesse + Vec3::NEG_Y * (G * p.gravite * dt) + cible * k) / (1.0 + k);
            q.position += q.vitesse * dt;
            i += 1;
        }
    }
}

/// Vent vu par les particules (m/s, monde). L'application le recopie de sa météo.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct VentParticules(pub Vec3);

/// Pas de Hermite borné (0 hors de [a, b]) ; 0 pour une entrée non finie.
pub fn lisse(a: f32, b: f32, x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Rotation (rad) d'une bouffée selon sa graine et son âge : elle tourne lentement en vieillissant.
pub fn rotation(graine: f32, age: f32) -> f32 {
    let sens = if graine < 0.5 { -1.0 } else { 1.0 };
    graine * std::f32::consts::TAU + sens * 0.4 * age
}

/// Luminance (cd/m²) d'une particule d'albédo 1 : ciel (part de l'éclairement solaire, plus la lumière ambiante)
/// et soleil direct (une bouffée diffuse la moitié de ce qu'elle reçoit). `eclairement` : lux de la lumière
/// directionnelle la plus forte ; `ambiante` : luminance de la lumière ambiante globale (cd/m²).
pub fn luminance(eclairement: f32, ambiante: f32) -> f32 {
    let e = fini(eclairement, 0.0, 200_000.0, 0.0);
    let a = fini(ambiante, 0.0, 100_000.0, 0.0);
    (e * (0.5 + 0.2)) / std::f32::consts::PI + a
}

/// Facteur de distance pour le tri : tiré à part pour être testé.
#[cfg_attr(not(feature = "rendu"), allow(dead_code))]
fn profondeur(camera: Vec3, avant: Vec3, p: Vec3) -> f32 {
    (p - camera).dot(avant)
}

#[cfg(feature = "rendu")]
pub mod chaleur;
#[cfg(feature = "rendu")]
pub use rendu::{McfParticulesPlugin, MesuresParticules, MiseAJourParticules, ReglagesParticules};

#[cfg(feature = "rendu")]
mod rendu {
    use super::*;
    use bevy::asset::{RenderAssetUsages, embedded_asset, embedded_path};
    use bevy::camera::visibility::NoFrustumCulling;
    use bevy::light::NotShadowCaster;
    use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexAttributeValues};
    use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
    use bevy::platform::time::Instant;
    use bevy::render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    };
    use bevy::shader::ShaderRef;

    /// Ensemble des systèmes des particules (`Update`) : émettre avant, lire après.
    #[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
    pub struct MiseAJourParticules;

    /// Réglages du rendu des particules.
    #[derive(Resource, Debug, Clone, Copy, PartialEq)]
    pub struct ReglagesParticules {
        /// Affiche les particules (la simulation continue).
        pub visibles: bool,
        /// Distance (m) sur laquelle une particule s'efface contre la scène (particules douces).
        pub douceur_m: f32,
        /// Tri du plus loin au plus proche (coût CPU : un tri d'indices par image).
        pub tri: bool,
    }

    impl Default for ReglagesParticules {
        fn default() -> Self {
            Self {
                visibles: true,
                douceur_m: 0.6,
                tri: true,
            }
        }
    }

    /// Temps CPU de la dernière image (ms) : simulation et recopie dans le maillage (tri compris).
    #[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
    pub struct MesuresParticules {
        /// Simulation ([`ReserveParticules::avancer`]).
        pub simulation_ms: f32,
        /// Tri et recopie dans le maillage.
        pub maillage_ms: f32,
    }

    /// Particules : simulation, maillage et matériau. Nécessite le rendu 3D de Bevy.
    pub struct McfParticulesPlugin;

    impl Plugin for McfParticulesPlugin {
        fn build(&self, app: &mut App) {
            embedded_asset!(app, "particules.wesl");
            super::chaleur::construire(app);
            app.add_plugins(MaterialPlugin::<MateriauParticules>::default())
                .init_resource::<ReserveParticules>()
                .init_resource::<VentParticules>()
                .init_resource::<ReglagesParticules>()
                .init_resource::<TamponsParticules>()
                .init_resource::<MesuresParticules>()
                .add_systems(Startup, creer_porteur)
                .add_systems(
                    Update,
                    (simuler, ecrire_maillage).chain().in_set(MiseAJourParticules),
                );
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
    pub(super) struct UniformesParticules {
        /// Luminance d'une particule d'albédo 1 (cd/m², linéaire).
        lumiere: Vec3,
        /// Distance d'effacement contre la scène (m).
        douceur: f32,
    }

    /// Matériau des particules douces.
    #[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
    pub struct MateriauParticules {
        #[uniform(0)]
        uniformes: UniformesParticules,
    }

    impl Material for MateriauParticules {
        fn vertex_shader() -> ShaderRef {
            chemin_shader()
        }

        fn fragment_shader() -> ShaderRef {
            chemin_shader()
        }

        fn alpha_mode(&self) -> AlphaMode {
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
            descriptor.vertex.buffers = vec![layout.0.get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
                Mesh::ATTRIBUTE_COLOR.at_shader_location(2),
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(3),
            ])?];
            descriptor.primitive.cull_mode = None;
            Ok(())
        }
    }

    fn chemin_shader() -> ShaderRef {
        ShaderRef::Path(
            bevy::asset::AssetPath::from_path_buf(embedded_path!("particules.wesl")).with_source("embedded"),
        )
    }

    /// Maillage et matériau des particules douces.
    #[derive(Resource, Debug, Clone)]
    struct PorteurParticules {
        maillage: Handle<Mesh>,
        materiau: Handle<MateriauParticules>,
    }

    /// Ordre de dessin, réservé une fois.
    #[derive(Resource, Debug)]
    struct TamponsParticules {
        ordre: Vec<(f32, u16)>,
    }

    impl Default for TamponsParticules {
        fn default() -> Self {
            Self {
                ordre: Vec::with_capacity(PLAFOND_GLOBAL),
            }
        }
    }

    const COINS: [[f32; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]];

    fn maillage_vide() -> Mesh {
        let mut indices = Vec::with_capacity(PLAFOND_GLOBAL * 6);
        for i in 0..PLAFOND_GLOBAL as u32 {
            let b = i * 4;
            indices.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
        }
        let n = PLAFOND_GLOBAL * 4;
        // Quads inutilisés : demi-taille nulle (dégénérés, rejetés dans le shader de sommets).
        // Réécrit à chaque image : il doit rester dans le monde principal.
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0_f32; 3]; n])
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_UV_0,
                (0..n).map(|i| COINS[i % 4]).collect::<Vec<_>>(),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0_f32; 4]; n])
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0_f32; 3]; n])
            .with_inserted_indices(Indices::U32(indices))
    }

    fn creer_porteur(
        mut commandes: Commands,
        mut maillages: ResMut<Assets<Mesh>>,
        mut materiaux: ResMut<Assets<MateriauParticules>>,
        reglages: Res<ReglagesParticules>,
    ) {
        let porteur = PorteurParticules {
            maillage: maillages.add(maillage_vide()),
            materiau: materiaux.add(MateriauParticules {
                uniformes: UniformesParticules {
                    lumiere: Vec3::splat(luminance(10_000.0, 0.0)),
                    douceur: reglages.douceur_m,
                },
            }),
        };
        commandes.spawn((
            Name::new("Particules (doux)"),
            Mesh3d(porteur.maillage.clone()),
            MeshMaterial3d(porteur.materiau.clone()),
            Transform::IDENTITY,
            // Les quads sont dépliés dans le shader : la boîte englobante du maillage n'a pas de sens.
            NoFrustumCulling,
            NotShadowCaster,
        ));
        commandes.insert_resource(porteur);
    }

    fn simuler(
        temps: Res<Time>,
        vent: Res<VentParticules>,
        mut reserve: ResMut<ReserveParticules>,
        mut mesures: ResMut<MesuresParticules>,
    ) {
        let debut = Instant::now();
        reserve.avancer(temps.delta_secs(), vent.0);
        mesures.simulation_ms = debut.elapsed().as_secs_f32() * 1000.0;
    }

    /// Recopie les particules dans le maillage (sans allocation : les tampons gardent leur capacité).
    #[allow(clippy::too_many_arguments)]
    fn ecrire_maillage(
        reserve: Res<ReserveParticules>,
        reglages: Res<ReglagesParticules>,
        porteur: Option<Res<PorteurParticules>>,
        cameras: Query<(&Camera, &GlobalTransform, &Projection)>,
        lumieres: Query<&DirectionalLight>,
        ambiante: Option<Res<GlobalAmbientLight>>,
        mut tampons: ResMut<TamponsParticules>,
        mut maillages: ResMut<Assets<Mesh>>,
        mut materiaux: ResMut<Assets<MateriauParticules>>,
        mut mesures: ResMut<MesuresParticules>,
        mut ecrites: Local<usize>,
    ) {
        let Some(porteur) = porteur else {
            return;
        };
        let debut = Instant::now();
        let n = if reglages.visibles { reserve.len() } else { 0 };
        // Rien à dessiner et rien de dessiné à l'image précédente : le maillage reste tel quel.
        if n == 0 && *ecrites == 0 {
            return;
        }
        // Caméra perspective active d'ordre le plus haut : tri depuis elle.
        let camera = cameras
            .iter()
            .filter(|(c, _, p)| c.is_active && matches!(p, Projection::Perspective(_)))
            .max_by_key(|(c, _, _)| c.order)
            .map(|(_, t, _)| (t.translation(), t.forward().as_vec3()));
        let ordre = &mut tampons.ordre;
        ordre.clear();
        let particules = reserve.particules();
        for (i, p) in particules.iter().take(n).enumerate() {
            let d = match camera {
                Some((c, avant)) if reglages.tri => profondeur(c, avant, p.position),
                _ => 0.0,
            };
            ordre.push((d, i as u16));
        }
        if reglages.tri && camera.is_some() {
            // Du plus loin au plus proche.
            ordre.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        }
        let Some(mut maillage) = maillages.get_mut(&porteur.maillage) else {
            return;
        };
        let a_effacer = (*ecrites).max(n);
        if let Some(VertexAttributeValues::Float32x3(positions)) =
            maillage.attribute_mut(Mesh::ATTRIBUTE_POSITION)
        {
            for (k, (_, i)) in ordre.iter().enumerate() {
                let p = particules[usize::from(*i)].position.to_array();
                positions[k * 4..k * 4 + 4].fill(p);
            }
        }
        if let Some(VertexAttributeValues::Float32x4(couleurs)) =
            maillage.attribute_mut(Mesh::ATTRIBUTE_COLOR)
        {
            for (k, (_, i)) in ordre.iter().enumerate() {
                let p = &particules[usize::from(*i)];
                let opacite = reserve
                    .prereglage(p.prereglage)
                    .map_or(0.0, |r| r.aspect(p.age / p.vie).1);
                couleurs[k * 4..k * 4 + 4].fill([p.couleur[0], p.couleur[1], p.couleur[2], opacite]);
            }
        }
        // (demi-taille, rotation, graine) dans l'attribut « normale ».
        if let Some(VertexAttributeValues::Float32x3(donnees)) =
            maillage.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
        {
            for (k, (_, i)) in ordre.iter().enumerate() {
                let p = &particules[usize::from(*i)];
                let taille = reserve
                    .prereglage(p.prereglage)
                    .map_or(0.0, |r| r.aspect(p.age / p.vie).0);
                donnees[k * 4..k * 4 + 4].fill([0.5 * taille, rotation(p.graine, p.age), p.graine]);
            }
            // Quads de l'image précédente qui ne servent plus : dégénérés.
            for d in donnees.iter_mut().take(a_effacer * 4).skip(n * 4) {
                *d = [0.0; 3];
            }
        }
        *ecrites = n;
        mesures.maillage_ms = debut.elapsed().as_secs_f32() * 1000.0;
        // Éclairage : mis à jour seulement s'il change de plus de 2 % (pas de matériau réécrit à chaque image).
        let eclairement = lumieres.iter().map(|l| l.illuminance).fold(0.0, f32::max);
        let uniformes = UniformesParticules {
            lumiere: Vec3::splat(luminance(eclairement, ambiante.map_or(0.0, |a| a.brightness))),
            douceur: reglages.douceur_m.max(0.01),
        };
        let change = materiaux.get(&porteur.materiau).is_some_and(|m| {
            let a = m.uniformes.lumiere.x;
            (a - uniformes.lumiere.x).abs() > 0.02 * a.max(1e-3) || m.uniformes.douceur != uniformes.douceur
        });
        if change && let Some(mut m) = materiaux.get_mut(&porteur.materiau) {
            m.uniformes = uniformes;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reserve_fumee() -> (ReserveParticules, IdPrereglage) {
        let mut r = ReserveParticules::default();
        let id = r.enregistrer(Prereglage::default()).expect("place libre");
        (r, id)
    }

    #[test]
    fn le_plafond_global_tient() {
        let (mut r, id) = reserve_fumee();
        let mut emises = 0;
        for _ in 0..100 {
            emises += r.emettre(id, Vec3::ZERO, Vec3::ZERO, 0.1, None, 1000);
        }
        assert_eq!(emises as usize, PLAFOND_GLOBAL);
        assert_eq!(r.len(), PLAFOND_GLOBAL);
        assert!(r.refusees > 0);
        r.regler_plafond(1000);
        assert_eq!(r.len(), 1000);
        r.regler_plafond(1_000_000);
        assert_eq!(r.plafond(), PLAFOND_GLOBAL);
    }

    #[test]
    fn une_emission_est_bornee() {
        let (mut r, id) = reserve_fumee();
        assert_eq!(
            r.emettre(id, Vec3::ZERO, Vec3::ZERO, 0.0, None, u32::MAX),
            EMISSION_MAX
        );
        assert_eq!(r.emettre(id, Vec3::NAN, Vec3::ZERO, 0.0, None, 10), 0);
        assert_eq!(
            r.emettre(IdPrereglage(60), Vec3::ZERO, Vec3::ZERO, 0.0, None, 10),
            0
        );
    }

    #[test]
    fn les_prereglages_sont_bornes() {
        let fou = Prereglage {
            vie_s: [f32::NAN, 1e9],
            taille_m: [-3.0, 1e6],
            opacite: [5.0, -1.0],
            apparition: 9.0,
            gravite: f32::INFINITY,
            trainee: 1e9,
            vent: -4.0,
            dispersion_m_s: 1e9,
            couleur: [2.0, f32::NAN, -1.0],
            materiau: MateriauParticule::Doux,
        }
        .borne();
        assert!(fou.vie_s[0] >= 0.05 && fou.vie_s[1] <= 20.0 && fou.vie_s[0] <= fou.vie_s[1]);
        assert!(fou.taille_m.iter().all(|t| (0.01..=20.0).contains(t)));
        assert!(fou.opacite.iter().all(|t| (0.0..=1.0).contains(t)));
        assert!(fou.apparition <= 0.5 && fou.gravite.is_finite() && fou.trainee <= 20.0 && fou.vent >= 0.0);
        assert!(fou.dispersion_m_s <= 30.0 && fou.couleur.iter().all(|c| (0.0..=1.0).contains(c)));
        let mut r = ReserveParticules::default();
        for _ in 0..PREREGLAGES_MAX {
            assert!(r.enregistrer(Prereglage::default()).is_some());
        }
        assert!(
            r.enregistrer(Prereglage::default()).is_none(),
            "nombre de préréglages borné"
        );
    }

    #[test]
    fn simulation_vie_gravite_vent() {
        let mut r = ReserveParticules::default();
        let lourde = r
            .enregistrer(Prereglage {
                vie_s: [1.0, 1.0],
                gravite: 1.0,
                trainee: 0.0,
                dispersion_m_s: 0.0,
                ..default()
            })
            .expect("place");
        let legere = r
            .enregistrer(Prereglage {
                vie_s: [5.0, 5.0],
                gravite: 0.0,
                trainee: 5.0,
                vent: 1.0,
                dispersion_m_s: 0.0,
                ..default()
            })
            .expect("place");
        r.emettre(lourde, Vec3::ZERO, Vec3::ZERO, 0.0, None, 1);
        r.emettre(legere, Vec3::ZERO, Vec3::ZERO, 0.0, None, 1);
        for _ in 0..50 {
            r.avancer(0.01, Vec3::new(4.0, 0.0, 0.0));
        }
        let p = r.particules();
        assert_eq!(p.len(), 2);
        let chute = p.iter().find(|q| q.prereglage == lourde).expect("lourde");
        // Chute libre 0,5 s : ≈ 1,2 m.
        assert!(
            (chute.position.y + 1.226).abs() < 0.05,
            "chute {}",
            chute.position.y
        );
        let vent = p.iter().find(|q| q.prereglage == legere).expect("légère");
        assert!(
            vent.vitesse.x > 3.5 && vent.vitesse.x <= 4.0,
            "suit le vent : {}",
            vent.vitesse.x
        );
        for _ in 0..60 {
            r.avancer(0.01, Vec3::ZERO);
        }
        assert_eq!(r.len(), 1, "la lourde (1 s) est morte");
        r.avancer(f32::NAN, Vec3::ZERO);
        r.avancer(1.0, Vec3::NAN);
        assert!(r.particules().iter().all(|q| q.position.is_finite()));
    }

    #[test]
    fn aspect_suit_la_vie() {
        let p = Prereglage {
            taille_m: [1.0, 3.0],
            opacite: [0.8, 0.0],
            apparition: 0.2,
            ..default()
        };
        assert_eq!(p.aspect(0.0), (1.0, 0.0));
        let (t, o) = p.aspect(0.2);
        assert!((t - 1.4).abs() < 1e-5 && (o - 0.64).abs() < 1e-5);
        assert_eq!(p.aspect(1.0), (3.0, 0.0));
        assert!(luminance(f32::NAN, f32::NAN) == 0.0 && luminance(100_000.0, 0.0) > 10_000.0);
        assert!(profondeur(Vec3::ZERO, Vec3::NEG_Z, Vec3::new(0.0, 0.0, -5.0)) > 0.0);
    }

    #[test]
    fn rotation_et_lisse() {
        assert!(rotation(0.25, 1.0).is_finite());
        assert_eq!(lisse(0.0, 1.0, -1.0), 0.0);
        assert_eq!(lisse(0.0, 1.0, 2.0), 1.0);
        assert_eq!(lisse(0.0, 1.0, f32::NAN), 0.0);
        assert!((lisse(0.0, 1.0, 0.5) - 0.5).abs() < 1e-6);
    }
}

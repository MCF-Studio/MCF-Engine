//! Gouttes d'eau sur l'objectif : réfraction (image inversée et floue dans chaque goutte, comme une petite
//! lentille), bord sombre, reflet, et traînée des grosses gouttes qui glissent vers le bas.
//!
//! Deux sources :
//! * la pluie, tant que la caméra est exposée : nombre de gouttes dosé par l'intensité de la pluie, plus quand
//!   la caméra regarde vers le ciel ou face au vent, aucune nouvelle goutte sous un abri (toit, pont, habitacle
//!   marqué [`AbriPrecipitations`](crate::AbriPrecipitations)) ni sous la neige ;
//! * les impacts proches ([`GouttesObjectif::ajouter`] : gerbe d'étrave d'un navire, éclaboussure).
//!
//! Aucun passage de rendu lorsque l'objectif est sec ; [`GOUTTES_MAX`] gouttes au plus, sans allocation.

use bevy::{
    asset::{AssetPath, embedded_asset, embedded_path},
    core_pipeline::{Core3dSystems, FullscreenShader, schedule::Core3d},
    prelude::*,
    render::{
        RenderApp, RenderStartup,
        diagnostic::RecordDiagnostics,
        extract_component::{
            ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
            UniformComponentPlugin,
        },
        render_resource::{
            binding_types::{sampler, texture_2d, uniform_buffer},
            *,
        },
        renderer::{RenderContext, RenderDevice, ViewQuery},
        view::ViewTarget,
    },
};

use crate::bruit::hash;
use crate::etat::EtatMeteo;

/// Nombre maximal de gouttes sur l'objectif d'une caméra.
pub const GOUTTES_MAX: usize = 24;

/// Composant optionnel d'une caméra 3D. Les coordonnées des gouttes sont locales à sa vue (0..1, y vers le bas).
#[derive(Component, Clone, Copy, Default, ExtractComponent, ShaderType)]
#[extract_app(RenderApp)]
pub struct GouttesObjectif {
    /// x, y : centre ; z : rayon (part de la hauteur de la vue) ; w : vie restante (s).
    gouttes: [Vec4; GOUTTES_MAX],
    /// x : haut de la traînée (y) ; y : vitesse de glissement (vue/s, 0 = immobile) ; z : vie initiale (s) ;
    /// w : graine (forme).
    trainees: [Vec4; GOUTTES_MAX],
    zone: Vec4,
    forme: Vec4,
}

impl GouttesObjectif {
    /// Dépose une goutte d'impact (graine déterministe), sans allocation. L'intensité est bornée.
    pub fn ajouter(&mut self, graine: f32, force: f32) {
        if !graine.is_finite() || !force.is_finite() || force <= 0.0 {
            return;
        }
        let h = |v: f32| (ops::sin(v) * 43758.547).fract().abs();
        let f = force.clamp(0.0, 1.0);
        self.deposer(
            Vec2::new(
                0.1 + h(graine * 71.3 + 0.7) * 0.8,
                0.12 + h(graine * 39.1 + 8.3) * 0.6,
            ),
            0.012 + f * 0.016,
            2.5 + h(graine * 17.0) * 2.0,
            h(graine * 5.3 + 1.1),
        );
    }

    /// Nombre de gouttes présentes.
    pub fn nombre(&self) -> usize {
        self.gouttes.iter().filter(|g| g.w > 0.0).count()
    }

    /// Place une goutte dans une case libre, sinon à la place de celle qui a le moins de vie.
    fn deposer(&mut self, centre: Vec2, rayon: f32, vie: f32, graine: f32) {
        let i = self.gouttes.iter().position(|g| g.w <= 0.0).unwrap_or_else(|| {
            self.gouttes
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.w.total_cmp(&b.1.w))
                .map_or(0, |(i, _)| i)
        });
        let rayon = rayon.clamp(0.002, RAYON_MAX);
        let vie = vie.clamp(0.1, VIE_MAX);
        self.gouttes[i] = Vec4::new(centre.x.clamp(0.0, 1.0), centre.y.clamp(0.0, 1.0), rayon, vie);
        // Les grosses gouttes glissent (après un court arrêt, voir `avancer`) ; les petites restent et sèchent.
        let vitesse = if rayon > SEUIL_GLISSEMENT {
            0.02 + (rayon - SEUIL_GLISSEMENT) * 4.0 + graine * 0.03
        } else {
            0.0
        };
        self.trainees[i] = Vec4::new(centre.y, vitesse, vie, graine);
    }

    /// Fait vieillir et glisser les gouttes de `dt` secondes.
    pub fn avancer(&mut self, dt: f32) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        for (g, t) in self.gouttes.iter_mut().zip(self.trainees.iter_mut()) {
            if g.w <= 0.0 {
                continue;
            }
            g.w = (g.w - dt).max(0.0);
            let age = t.z - g.w;
            // Arrêt de 0,4 s, puis glissement qui accélère un peu ; la goutte perd de l'eau dans sa traînée.
            if t.y > 0.0 && age > 0.4 {
                g.y += t.y * dt * (1.0 + age * 0.3);
                g.z = (g.z - dt * 0.0015).max(0.004);
                if g.y > 1.05 {
                    g.w = 0.0;
                }
            }
        }
    }
}

/// Rayon maximal d'une goutte (part de la hauteur de la vue).
pub const RAYON_MAX: f32 = 0.032;
/// Durée de vie maximale d'une goutte (s).
pub const VIE_MAX: f32 = 8.0;
/// Rayon à partir duquel une goutte glisse.
const SEUIL_GLISSEMENT: f32 = 0.013;

/// Réglages des gouttes de pluie sur l'objectif.
#[derive(Resource, Reflect, Debug, Clone, PartialEq)]
#[reflect(Resource, Default)]
pub struct ReglagesGouttes {
    /// Gouttes déposées par la pluie (les impacts restent actifs).
    pub pluie: bool,
    /// Gouttes par seconde sous une pluie maximale, caméra face à la pluie.
    pub cadence_max: f32,
    /// Multiplie la taille des gouttes de pluie.
    pub taille: f32,
}

impl Default for ReglagesGouttes {
    fn default() -> Self {
        Self {
            pluie: true,
            cadence_max: 12.0,
            taille: 1.0,
        }
    }
}

/// Cadence de dépôt (gouttes / s) pour une pluie `pluie` (0..1) et une caméra qui regarde vers `avant`, sous un
/// vent `vent` (m/s). Plus de gouttes face au ciel ou au vent, très peu en regardant le sol.
pub fn cadence_pluie(pluie: f32, avant: Vec3, vent: Vec3, cadence_max: f32) -> f32 {
    if !(pluie.is_finite() && avant.is_finite() && vent.is_finite()) || pluie <= 0.0 {
        return 0.0;
    }
    // Direction d'où vient la pluie : du ciel, inclinée par le vent (chute ≈ 7 m/s).
    let vient_de = (Vec3::Y * 7.0 - vent).normalize_or(Vec3::Y);
    // Jamais nul : les rafales et les remous déposent toujours un peu d'eau sur l'objectif.
    let face = 0.15 + 0.85 * (avant.normalize_or_zero().dot(vient_de) + 0.25).clamp(0.0, 1.0);
    cadence_max.clamp(0.0, 30.0) * pluie.clamp(0.0, 1.0) * face
}

/// Post-traitement commun aux navires et aux autres sources d'éclaboussures. Peut être ajouté par plusieurs
/// plugins (océan, précipitations) : il ne s'installe qu'une fois.
pub struct McfGouttesPlugin;
impl Plugin for McfGouttesPlugin {
    fn build(&self, app: &mut App) {
        #[derive(Resource)]
        struct GouttesInstallees;
        if app.world().contains_resource::<GouttesInstallees>() {
            return;
        }
        app.insert_resource(GouttesInstallees);
        embedded_asset!(app, "gouttes.wesl");
        app.add_plugins((
            ExtractComponentPlugin::<GouttesObjectif>::default(),
            UniformComponentPlugin::<GouttesObjectif>::default(),
        ))
        .register_type::<ReglagesGouttes>()
        .init_resource::<ReglagesGouttes>()
        .add_systems(
            Update,
            (pluie_sur_objectif, avancer).chain().after(crate::MiseAJourMeteo),
        );
        if let Some(r) = app.get_sub_app_mut(RenderApp) {
            r.add_systems(RenderStartup, preparer).add_systems(
                Core3d,
                dessiner
                    .in_set(Core3dSystems::PostProcess)
                    // Les deux passes échangent les mêmes textures : ordre explicite indispensable.
                    .after(bevy::core_pipeline::tonemapping::tonemapping),
            );
        }
    }

    fn is_unique(&self) -> bool {
        false
    }
}

/// Gouttes de pluie : tirage déterministe (hachage), une goutte au plus par caméra et par image.
fn pluie_sur_objectif(
    temps: Res<Time>,
    reglages: Res<ReglagesGouttes>,
    etat: Option<Res<EtatMeteo>>,
    abris: Option<Res<crate::abris::CarteAbris>>,
    mut alea: Local<u32>,
    mut cameras: Query<(&GlobalTransform, &mut GouttesObjectif)>,
) {
    let Some(etat) = etat else { return };
    let pluie = etat.pluie();
    if !reglages.pluie || pluie <= 0.01 {
        return;
    }
    let dt = temps.delta_secs().clamp(0.0, 0.1);
    let mut tirer = || {
        *alea = hash(alea.wrapping_add(0x9e37_79b9));
        (*alea & 0x00ff_ffff) as f32 / 16_777_216.0
    };
    for (t, mut g) in &mut cameras {
        if abris.as_ref().is_some_and(|a| a.a_l_abri(t.translation())) {
            continue;
        }
        let cadence = cadence_pluie(pluie, t.forward().as_vec3(), etat.vent(), reglages.cadence_max);
        if tirer() >= cadence * dt {
            continue;
        }
        let (x, y, u, v) = (tirer(), tirer(), tirer(), tirer());
        // Surtout des petites gouttes ; plus grosses et plus nombreuses sous une forte pluie.
        let rayon = (0.008 + 0.022 * u * u) * (0.8 + 0.5 * pluie) * reglages.taille.clamp(0.2, 3.0);
        g.deposer(Vec2::new(x, y * 1.1 - 0.05), rayon, 2.0 + v * 4.0, u);
    }
}

fn avancer(temps: Res<Time>, mut cameras: Query<(&Camera, &mut GouttesObjectif)>) {
    for (c, mut g) in &mut cameras {
        g.avancer(temps.delta_secs());
        if let (Some(rect), Some(taille)) = (c.physical_viewport_rect(), c.physical_target_size()) {
            let t = taille.as_vec2().max(Vec2::ONE);
            let min = rect.min.as_vec2() / t;
            let max = rect.max.as_vec2() / t;
            let zone = Vec4::new(min.x, min.y, max.x, max.y);
            let aspect = rect.width() as f32 / rect.height().max(1) as f32;
            // Écrit seulement si ça change : pas de détection de changement inutile.
            if g.zone != zone || g.forme.x != aspect {
                g.zone = zone;
                g.forme.x = aspect;
            }
        }
    }
}

#[derive(Resource)]
struct PipelineGouttes {
    layout: BindGroupLayoutDescriptor,
    sampler: Sampler,
    hdr: CachedRenderPipelineId,
    standard: CachedRenderPipelineId,
}

fn preparer(
    mut commandes: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    cache: Res<PipelineCache>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "gouttes",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<GouttesObjectif>(true),
            ),
        ),
    );
    let shader =
        assets.load(AssetPath::from_path_buf(embedded_path!("gouttes.wesl")).with_source("embedded"));
    let construire = |format| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("Gouttes sur l'objectif".into()),
            layout: vec![layout.clone()],
            vertex: fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        })
    };
    commandes.insert_resource(PipelineGouttes {
        hdr: construire(TextureFormat::Rgba16Float),
        standard: construire(TextureFormat::Rgba8UnormSrgb),
        layout,
        sampler: device.create_sampler(&SamplerDescriptor {
            label: Some("gouttes"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            ..default()
        }),
    });
}

fn dessiner(
    vue: ViewQuery<(
        &ViewTarget,
        &GouttesObjectif,
        &DynamicUniformIndex<GouttesObjectif>,
    )>,
    pipeline: Option<Res<PipelineGouttes>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    uniformes: Res<ComponentUniforms<GouttesObjectif>>,
    mut ctx: RenderContext,
) {
    let (cible, g, index) = vue.into_inner();
    if !g.gouttes.iter().any(|g| g.w > 0.0) {
        return;
    }
    let Some(p) = pipeline else { return };
    let id = match cible.main_texture_format() {
        TextureFormat::Rgba16Float => p.hdr,
        TextureFormat::Rgba8UnormSrgb => p.standard,
        _ => return,
    };
    let (Some(pipeline), Some(binding)) = (cache.get_render_pipeline(id), uniformes.uniforms().binding())
    else {
        return;
    };
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let sortie = cible.post_process_write();
    let groupe = device.create_bind_group(
        "gouttes",
        &cache.get_bind_group_layout(&p.layout),
        &BindGroupEntries::sequential((sortie.source, &p.sampler, binding)),
    );
    let mut passe = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("Gouttes sur l'objectif"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: sortie.destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations::default(),
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let span = diagnostics.pass_span(&mut passe, "gouttes_objectif");
    passe.set_pipeline(pipeline);
    passe.set_bind_group(0, &groupe, &[index.index()]);
    passe.draw(0..3, 0..1);
    span.end(&mut passe);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bornees(g: &GouttesObjectif) -> bool {
        g.gouttes.iter().zip(g.trainees.iter()).all(|(d, t)| {
            d.is_finite()
                && t.is_finite()
                && (0.0..=1.05).contains(&d.x)
                && d.z <= RAYON_MAX
                && d.w <= VIE_MAX
                && t.y >= 0.0
        })
    }

    #[test]
    fn gouttes_bornees_sans_nan() {
        let mut g = GouttesObjectif::default();
        g.ajouter(f32::NAN, 1.0);
        assert!(g.gouttes.iter().all(|d| d.w == 0.0));
        for i in 0..100 {
            g.ajouter(i as f32, 2.0);
        }
        assert_eq!(g.nombre(), GOUTTES_MAX);
        assert!(bornees(&g));
        for _ in 0..200 {
            g.avancer(0.05);
            assert!(bornees(&g));
        }
        // Toutes ont séché ou glissé hors de la vue.
        assert_eq!(g.nombre(), 0);
    }

    #[test]
    fn grosses_gouttes_glissent_petites_restent() {
        let mut g = GouttesObjectif::default();
        g.deposer(Vec2::new(0.3, 0.2), 0.025, 5.0, 0.5);
        g.deposer(Vec2::new(0.6, 0.2), 0.006, 5.0, 0.5);
        for _ in 0..20 {
            g.avancer(0.1);
        }
        assert!(
            g.gouttes[0].y > 0.25,
            "la grosse goutte a glissé : {}",
            g.gouttes[0].y
        );
        assert_eq!(g.gouttes[1].y, 0.2, "la petite reste en place");
        // La traînée part de là où la goutte s'est posée.
        assert_eq!(g.trainees[0].x, 0.2);
    }

    #[test]
    fn cadence_dosee_par_la_pluie_et_l_orientation() {
        let vent = Vec3::ZERO;
        let max = 12.0;
        assert_eq!(cadence_pluie(0.0, Vec3::NEG_Z, vent, max), 0.0);
        assert_eq!(cadence_pluie(f32::NAN, Vec3::NEG_Z, vent, max), 0.0);
        let faible = cadence_pluie(0.2, Vec3::NEG_Z, vent, max);
        let forte = cadence_pluie(1.0, Vec3::NEG_Z, vent, max);
        assert!(faible > 0.0 && forte > faible * 4.0);
        // Face au ciel : bien plus que vers le sol.
        assert!(cadence_pluie(0.6, Vec3::Y, vent, max) > 5.0 * cadence_pluie(0.6, Vec3::NEG_Y, vent, max));
        // Le vent souffle vers +X : la pluie vient de −X, plus de gouttes en regardant vers −X.
        let vent = Vec3::new(15.0, 0.0, 0.0);
        assert!(cadence_pluie(1.0, Vec3::NEG_X, vent, max) > cadence_pluie(1.0, Vec3::X, vent, max));
        assert!(cadence_pluie(1.0, Vec3::Y, vent, max) <= max);
    }
}

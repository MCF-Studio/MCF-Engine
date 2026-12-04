//! Quelques gouttes réfractantes sur l'objectif, déclenchées par un impact proche.
//! Aucun passage de rendu lorsque l'objectif est sec ; huit gouttes au maximum.

use bevy::{
    asset::{AssetPath, embedded_asset, embedded_path},
    core_pipeline::{Core3dSystems, FullscreenShader, schedule::Core3d},
    prelude::*,
    render::{
        RenderApp, RenderStartup,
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

/// Composant optionnel d'une caméra 3D. Les coordonnées des gouttes sont locales à sa vue.
#[derive(Component, Clone, Copy, Default, ExtractComponent, ShaderType)]
#[extract_app(RenderApp)]
pub struct GouttesObjectif {
    gouttes: [Vec4; 8],
    zone: Vec4,
    forme: Vec4,
}

impl GouttesObjectif {
    /// Dépose une goutte (graine déterministe), sans allocation. L'intensité est bornée.
    pub fn ajouter(&mut self, graine: f32, force: f32) {
        if !graine.is_finite() || !force.is_finite() || force <= 0.0 {
            return;
        }
        let i = self.gouttes.iter().position(|g| g.w <= 0.0).unwrap_or_else(|| {
            self.gouttes
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.w.total_cmp(&b.1.w))
                .map_or(0, |(i, _)| i)
        });
        let h = |v: f32| (ops::sin(v) * 43758.547).fract().abs();
        self.gouttes[i] = Vec4::new(
            0.12 + h(graine * 71.3 + 0.7) * 0.76,
            0.15 + h(graine * 39.1 + 8.3) * 0.55,
            0.008 + force.clamp(0.0, 1.0) * 0.011,
            2.0 + h(graine * 17.0) * 2.0,
        );
    }
}

/// Post-traitement commun aux navires et aux autres sources d'éclaboussures.
pub struct McfGouttesPlugin;
impl Plugin for McfGouttesPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "gouttes.wesl");
        app.add_plugins((
            ExtractComponentPlugin::<GouttesObjectif>::default(),
            UniformComponentPlugin::<GouttesObjectif>::default(),
        ))
        .add_systems(Update, avancer);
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
}

fn avancer(temps: Res<Time>, mut cameras: Query<(&Camera, &mut GouttesObjectif)>) {
    for (c, mut g) in &mut cameras {
        let dt = temps.delta_secs().min(0.1);
        for goutte in &mut g.gouttes {
            goutte.w = (goutte.w - dt).max(0.0);
            goutte.y += dt * 0.025;
        }
        if let (Some(rect), Some(taille)) = (c.physical_viewport_rect(), c.physical_target_size()) {
            let t = taille.as_vec2().max(Vec2::ONE);
            let min = rect.min.as_vec2() / t;
            let max = rect.max.as_vec2() / t;
            g.zone = Vec4::new(min.x, min.y, max.x, max.y);
            g.forme.x = rect.width() as f32 / rect.height().max(1) as f32;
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
        sampler: device.create_sampler(&SamplerDescriptor::default()),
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
    passe.set_pipeline(pipeline);
    passe.set_bind_group(0, &groupe, &[index.index()]);
    passe.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gouttes_bornees_sans_nan() {
        let mut g = GouttesObjectif::default();
        g.ajouter(f32::NAN, 1.0);
        assert!(g.gouttes.iter().all(|d| d.w == 0.0));
        for i in 0..100 {
            g.ajouter(i as f32, 2.0);
        }
        assert!(g.gouttes.iter().all(|d| d.is_finite()
            && d.x > 0.0
            && d.x < 1.0
            && d.z <= 0.02
            && d.w <= 4.0));
    }
}

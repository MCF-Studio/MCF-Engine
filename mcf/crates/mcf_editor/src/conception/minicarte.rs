//! Mini-carte en image (E3 étape 1, `mcf/docs/e3-terrain-lointain.md`).
//!
//! En disposition « perspective », la caméra Plan ne dessine plus toute la scène Plan à chaque image (≈ 6 800
//! entités, 2,4 M triangles : 35 → 60 i/s en survol sans modèles, mesure du 2026-12-15). Une caméra hors écran
//! dessine la scène Plan **une fois** dans une texture, refaite quand la carte change (délai court après un geste),
//! puis l'interface affiche cette image. Ce qui bouge reste vivant, dessiné par-dessus en egui : position et cap de la
//! caméra 3D, sélection, curseur. Le Plan complet reste pour les dispositions « plan » et « partagée ».

use bevy::{
    camera::{Hdr, RenderTarget, visibility::RenderLayers},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    gizmos::config::GizmoConfigStore,
    prelude::*,
    render::render_resource::TextureFormat,
    window::PrimaryWindow,
};
use bevy_egui::{EguiContexts, EguiTextureHandle, EguiUserTextures, egui};

use super::{
    COUCHE_PLAN, Disposition, Edition, Projet, Selection, ZoneVues,
    calques::Calques,
    camera::{Vue, rect_de},
    outils::{GizmosPlan, GizmosPlanDessus},
    scene::{Affiche, Partie},
};

/// Côté de l'image (px). La vignette fait 340 px logiques au plus : 1024 px laissent de la marge pour un écran à
/// échelle 2 (4 Mio en RGBA8, au lieu de 16 Mio pour 2048 px).
const COTE_IMAGE: u32 = 1024;
/// Délai après le dernier changement avant de refaire l'image (s) : pas une image par coup de pinceau.
const DELAI_S: f32 = 0.4;
/// Attente maximale pendant une suite de changements (s) : l'image suit quand même un geste long.
const ATTENTE_MAX_S: f32 = 2.0;
/// Images où la caméra hors écran reste active pour un refait : la scène posée à l'image du déclenchement est
/// extraite à l'image suivante.
const IMAGES_ACTIVES: u8 = 3;
/// Premier refait : la vue est neuve, ses pipelines se compilent en tâche de fond et les lots sans pipeline prêt
/// ne sont pas dessinés (image vide vue le 2026-12-15 avec 2 images). Une seconde environ.
const IMAGES_ACTIVES_PREMIER: u8 = 60;
/// Refaits de confirmation, en secondes après la fin du premier refait. Au lancement, les pipelines de la vue hors
/// écran peuvent ne pas être prêts au bout de [`IMAGES_ACTIVES_PREMIER`] images (constaté le 2026-12-19 la nuit,
/// lancement avec `MCF_HEURE` : étoiles, lune et vitres à compiler en plus ; image vide = couleur de fond seule).
/// Coût : [`IMAGES_ACTIVES`] images d'une vue orthographique hors écran, deux fois par lancement.
const CONFIRMATIONS_S: [f32; 2] = [5.0, 20.0];
/// Marge autour de la carte, comme l'ancienne mini-carte (`camera::appliquer`).
const MARGE: f32 = 1.04;

/// Caméra hors écran qui dessine la scène Plan dans l'image de la mini-carte.
#[derive(Component)]
struct CameraMiniCarte;

/// Image de la mini-carte et état du refait.
#[derive(Resource)]
pub struct MiniCarte {
    /// Image dans egui (poignée forte : garde l'image en vie, avec la cible de la caméra).
    texture: Option<egui::TextureId>,
    /// Centre `(x, z)` et côté (m) du carré dessiné.
    centre: Vec2,
    cote_m: f32,
    /// Un changement attend un refait : secondes depuis le dernier changement et depuis le premier.
    en_attente: Option<(f32, f32)>,
    /// Images restantes où la caméra hors écran est active.
    actives: u8,
    /// Une image a déjà été faite.
    prete: bool,
    /// Révisions et disposition vues à l'image précédente.
    revisions: Option<mcf_carte::Revisions>,
    disposition: Option<Disposition>,
    /// Nombre de refaits (journal, essais).
    pub refaits: u64,
    /// Refaits de confirmation déjà faits, et secondes depuis la fin du premier refait.
    confirmations: usize,
    depuis_premier: f32,
}

pub struct MiniCartePlugin;

impl Plugin for MiniCartePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(crate::moteur::Module::Carte),
            creer.in_set(crate::moteur::Preparation::Principale),
        )
        .add_systems(
            PostUpdate,
            (surveiller, gizmos_plan).chain().in_set(crate::moteur::CARTE),
        )
        .add_systems(
            bevy_egui::EguiPrimaryContextPass,
            afficher.in_set(crate::moteur::CARTE),
        );
    }
}

/// Carré `(centre, côté)` dessiné : toute la carte et une marge.
fn cadre(projet: &Projet) -> (Vec2, f32) {
    let (a, b) = projet.carte.manifeste.bornes();
    let centre = Vec2::new(((a[0] + b[0]) * 0.5) as f32, ((a[1] + b[1]) * 0.5) as f32);
    let cote = (b[0] - a[0]).max(b[1] - a[1]) as f32;
    (centre, cote * MARGE)
}

fn creer(
    mut commands: Commands,
    projet: Res<Projet>,
    mut images: ResMut<Assets<Image>>,
    mut textures: ResMut<EguiUserTextures>,
) {
    // Même format que les images PNG affichées par egui (atlas des marqueurs) : couleurs sRGB exactes.
    let image = images.add(Image::new_target_texture(
        COTE_IMAGE,
        COTE_IMAGE,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    let (centre, cote_m) = cadre(&projet);
    let haut = projet.carte.manifeste.altitude_max_m as f32 + 600.0;
    commands.spawn((
        CameraMiniCarte,
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection {
            near: 0.0,
            far: haut + 1_000.0,
            scaling_mode: bevy::camera::ScalingMode::Fixed {
                width: cote_m,
                height: cote_m,
            },
            ..OrthographicProjection::default_3d()
        }),
        Camera {
            order: -1,
            is_active: false,
            clear_color: ClearColorConfig::Custom(Color::srgb(0.93, 0.93, 0.9)),
            ..default()
        },
        RenderTarget::Image(image.clone().into()),
        // Comme la caméra Plan (HDR, sans tonemapping) : mêmes pipelines, déjà compilés quand le Plan a été affiché,
        // et couleurs exactes des aplats.
        Hdr,
        Tonemapping::None,
        DebandDither::Disabled,
        RenderLayers::from_layers(&[0, COUCHE_PLAN]),
        // Nord (−Z) en haut de l'image.
        Transform::from_xyz(centre.x, haut, centre.y)
            .looking_at(Vec3::new(centre.x, 0.0, centre.y), -Vec3::Z),
    ));
    let texture = Some(textures.add_image(EguiTextureHandle::Strong(image)));
    commands.insert_resource(MiniCarte {
        texture,
        centre,
        cote_m,
        en_attente: Some((0.0, 0.0)),
        actives: 0,
        prete: false,
        revisions: None,
        disposition: None,
        refaits: 0,
        confirmations: 0,
        depuis_premier: 0.0,
    });
}

/// Décide quand refaire l'image et active la caméra hors écran pendant [`IMAGES_ACTIVES`] images.
#[allow(clippy::too_many_arguments)]
fn surveiller(
    temps: Res<Time>,
    projet: Res<Projet>,
    edition: Res<Edition>,
    calques: Res<Calques>,
    affiche: Res<Affiche>,
    parties_ajoutees: Query<(), Added<Partie>>,
    materiaux_changes: Query<(), (With<Partie>, Changed<MeshMaterial3d<StandardMaterial>>)>,
    mini: Option<ResMut<MiniCarte>>,
    mut cameras: Query<(&mut Camera, &mut Transform, &mut Projection), With<CameraMiniCarte>>,
) {
    let Some(mut mini) = mini else {
        return;
    };
    let Ok((mut camera, mut t, mut projection)) = cameras.single_mut() else {
        return;
    };
    let r = projet.carte.revisions;
    let change = mini.revisions != Some(r)
        || calques.is_changed()
        || affiche.is_changed()
        || !parties_ajoutees.is_empty()
        || !materiaux_changes.is_empty();
    mini.revisions = Some(r);
    // Retour à la vue 3D (clic sur la vignette puis retour, F2, Tab) : image refaite tout de suite.
    let entree =
        mini.disposition != Some(edition.disposition) && edition.disposition == Disposition::Perspective;
    mini.disposition = Some(edition.disposition);
    let dt = temps.delta_secs();
    if change {
        mini.en_attente = Some(mini.en_attente.map_or((0.0, 0.0), |(_, depuis)| (0.0, depuis)));
    } else if let Some((calme, depuis)) = mini.en_attente {
        mini.en_attente = Some((calme + dt, depuis + dt));
    }
    if mini.actives > 0 {
        mini.actives -= 1;
        if mini.actives == 0 {
            mini.prete = true;
        }
    }
    if let Some(&echeance) = CONFIRMATIONS_S.get(mini.confirmations)
        && mini.prete
    {
        mini.depuis_premier += dt;
        if mini.depuis_premier >= echeance && mini.en_attente.is_none() {
            mini.confirmations += 1;
            mini.en_attente = Some((DELAI_S, 0.0));
        }
    }
    // L'image ne sert qu'en vue 3D : hors de cette disposition, le refait attend le retour.
    let pret = mini
        .en_attente
        .is_some_and(|(calme, depuis)| calme >= DELAI_S || depuis >= ATTENTE_MAX_S);
    if edition.disposition == Disposition::Perspective && (entree || pret) && mini.actives == 0 {
        mini.en_attente = None;
        mini.actives = if mini.prete {
            IMAGES_ACTIVES
        } else {
            IMAGES_ACTIVES_PREMIER
        };
        mini.refaits += 1;
        info!("mini-carte : image refaite (n° {})", mini.refaits);
        // Le manifeste (bornes, altitude) a pu changer.
        let (centre, cote_m) = cadre(&projet);
        let haut = projet.carte.manifeste.altitude_max_m as f32 + 600.0;
        mini.centre = centre;
        mini.cote_m = cote_m;
        *t = Transform::from_xyz(centre.x, haut, centre.y)
            .looking_at(Vec3::new(centre.x, 0.0, centre.y), -Vec3::Z);
        if let Projection::Orthographic(o) = &mut *projection {
            o.far = haut + 1_000.0;
            o.scaling_mode = bevy::camera::ScalingMode::Fixed {
                width: cote_m,
                height: cote_m,
            };
        }
    }
    let active = mini.actives > 0;
    if camera.is_active != active {
        camera.is_active = active;
    }
}

/// Repères du Plan (gizmos) coupés en vue 3D : la caméra Plan est alors inactive, et la caméra hors écran ne doit
/// pas figer dans l'image un repère qui bouge (sélection, caméra). Ils sont redessinés en egui par [`afficher`].
fn gizmos_plan(edition: Res<Edition>, mut store: ResMut<GizmoConfigStore>) {
    let actifs = edition.disposition != Disposition::Perspective;
    let (c, _) = store.config_mut::<GizmosPlan>();
    if c.enabled != actifs {
        c.enabled = actifs;
    }
    let (c, _) = store.config_mut::<GizmosPlanDessus>();
    if c.enabled != actifs {
        c.enabled = actifs;
    }
}

/// Point `(x, z)` du monde vers l'écran, dans la vignette `rect`.
fn vers_ecran(mini: &MiniCarte, rect: egui::Rect, p: Vec2) -> egui::Pos2 {
    let u = (p - mini.centre) / mini.cote_m + Vec2::splat(0.5);
    rect.min + egui::vec2(u.x * rect.width(), u.y * rect.height())
}

/// Vignette : image figée de la carte, puis caméra 3D, sélection et curseur par-dessus.
#[allow(clippy::too_many_arguments)]
fn afficher(
    mut contexts: EguiContexts,
    window: Single<&Window, With<PrimaryWindow>>,
    zone: Res<ZoneVues>,
    edition: Res<Edition>,
    projet: Res<Projet>,
    mini: Option<Res<MiniCarte>>,
    cameras: Query<(&Vue, &GlobalTransform)>,
) -> Result {
    let Some(mini) = mini else {
        return Ok(());
    };
    if edition.disposition != Disposition::Perspective {
        return Ok(());
    }
    let Some(r) = rect_de(Vue::Plan, zone.rect, edition.disposition).filter(|r| r.width() >= 8.0) else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    let rect = egui::Rect::from_min_max(egui::pos2(r.min.x, r.min.y), egui::pos2(r.max.x, r.max.y));
    let peintre = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("minicarte"),
        ))
        .with_clip_rect(rect);
    match (mini.texture, mini.prete) {
        (Some(t), true) => peintre.image(
            t,
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        ),
        _ => peintre.rect_filled(rect, 0.0, egui::Color32::from_rgb(237, 237, 230)),
    };
    // Sélection : un point par bâtiment ou objet choisi (à l'échelle de la vignette, ≈ 100 m par pixel).
    let jaune = egui::Color32::from_rgb(255, 210, 40);
    let points: Vec<Vec2> = match &edition.selection {
        Selection::Batiments(ids) => ids
            .iter()
            .filter_map(|id| projet.carte.batiments.get(id))
            .filter(|b| !b.empreinte.is_empty())
            .map(|b| {
                let n = b.empreinte.len() as f64;
                let (x, z) = b
                    .empreinte
                    .iter()
                    .fold((0.0, 0.0), |(x, z), p| (x + p[0], z + p[1]));
                Vec2::new((x / n) as f32, (z / n) as f32)
            })
            .collect(),
        Selection::Objets(ids) => ids
            .iter()
            .filter_map(|id| projet.carte.decor.get(id))
            .map(|o| Vec2::new(o.position[0] as f32, o.position[1] as f32))
            .collect(),
        _ => Vec::new(),
    };
    for p in points.iter().take(500) {
        peintre.circle(
            vers_ecran(&mini, rect, *p),
            3.0,
            jaune,
            egui::Stroke::new(1.0, egui::Color32::BLACK),
        );
    }
    // Caméra 3D : sa position et son cap (vue de dessus), quel que soit le mode (orbite, conduite, promenade).
    if let Some((_, gt)) = cameras.iter().find(|(v, _)| **v == Vue::Perspective) {
        let pos = gt.translation();
        let avant = gt.forward().as_vec3();
        let cap = Vec2::new(avant.x, avant.z).try_normalize().unwrap_or(Vec2::NEG_Y);
        let oeil = vers_ecran(&mini, rect, Vec2::new(pos.x, pos.z));
        let rouge = egui::Color32::from_rgb(230, 51, 38);
        let trait_ = egui::Stroke::new(2.0, rouge);
        // Cône de vue de 18 px, ouvert de ± 30°.
        for angle in [-0.52_f32, 0.52] {
            let d = Vec2::from_angle(angle).rotate(cap) * 18.0;
            peintre.line_segment([oeil, oeil + egui::vec2(d.x, d.y)], trait_);
        }
        peintre.circle(oeil, 3.5, rouge, egui::Stroke::new(1.0, egui::Color32::WHITE));
    }
    // Curseur sur la vignette : réticule fin.
    if let Some(c) = window.cursor_position()
        && rect.contains(egui::pos2(c.x, c.y))
    {
        let gris = egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(20, 20, 20, 160));
        peintre.line_segment([egui::pos2(rect.min.x, c.y), egui::pos2(rect.max.x, c.y)], gris);
        peintre.line_segment([egui::pos2(c.x, rect.min.y), egui::pos2(c.x, rect.max.y)], gris);
    }
    peintre.rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(1.0, egui::Color32::from_rgb(60, 60, 60)),
        egui::StrokeKind::Inside,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mini(centre: Vec2, cote_m: f32) -> MiniCarte {
        MiniCarte {
            texture: None,
            centre,
            cote_m,
            en_attente: None,
            actives: 0,
            prete: false,
            revisions: None,
            disposition: None,
            refaits: 0,
            confirmations: 0,
            depuis_premier: 0.0,
        }
    }

    #[test]
    fn centre_et_coins_de_la_vignette() {
        let m = mini(Vec2::new(100.0, -50.0), 2_000.0);
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(200.0, 200.0));
        assert_eq!(
            vers_ecran(&m, rect, Vec2::new(100.0, -50.0)),
            egui::pos2(110.0, 120.0)
        );
        // Nord (−Z) en haut, ouest (−X) à gauche.
        assert_eq!(
            vers_ecran(&m, rect, Vec2::new(-900.0, -1_050.0)),
            egui::pos2(10.0, 20.0)
        );
        assert_eq!(
            vers_ecran(&m, rect, Vec2::new(1_100.0, 950.0)),
            egui::pos2(210.0, 220.0)
        );
    }
}

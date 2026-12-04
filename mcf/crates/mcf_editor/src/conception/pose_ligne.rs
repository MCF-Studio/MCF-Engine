//! Pose de murs et barrières en ligne : mesure du modèle chargé, tracé, aperçu des boîtes, transaction unique.
//! Une scène cachée sert uniquement à mesurer les boîtes dans le repère du modèle ; elle est retirée ensuite.

use bevy::{camera::primitives::Aabb, prelude::*, world_serialization::WorldInstanceReady};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use mcf_carte::{
    bibliotheque::Place,
    ligne_objets::{self, AxeLigne, EmpriseLigne},
};
use mcf_geo::P2;

use super::{
    Edition, Outil, Projet, Selection, ZoneVues, bibliotheque, decor,
    outils::{GizmosDessus, GizmosPlanDessus, REPERES_PLAN_M, Reperes, SystemesOutils},
};

pub struct PoseLignePlugin;

impl Plugin for PoseLignePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Etat>()
            .add_systems(
                Update,
                (mesurer, interagir, dessiner)
                    .chain()
                    .after(SystemesOutils)
                    .in_set(crate::moteur::CARTE),
            )
            .add_systems(EguiPrimaryContextPass, panneau.in_set(crate::moteur::CARTE));
    }
}

#[derive(Resource, Default)]
struct Etat {
    place: Option<Place>,
    modele: String,
    nom: String,
    attente: Option<Mesure>,
    emprise: Option<Result<EmpriseLigne, String>>,
    debut: Option<P2>,
    fin: Option<P2>,
    appui: Option<Vec2>,
    axe: AxeLigne,
    inverser: bool,
    espaces: bool,
    ecart_m: f64,
    valider: bool,
}

impl Etat {
    fn ecart(&self) -> f64 {
        if self.espaces { self.ecart_m } else { 0.0 }
    }
}

struct Mesure {
    racine: Entity,
    scene: Handle<bevy::world_serialization::WorldAsset>,
    images_pretes: u8,
    depuis: std::time::Instant,
}

#[derive(Component)]
struct Pret;

fn pret(ev: On<WorldInstanceReady>, mut commands: Commands) {
    commands.entity(ev.event_target()).insert(Pret);
}

fn agrandir(min: &mut Vec3, max: &mut Vec3, gt: &GlobalTransform, boite: &Aabb) {
    let c = Vec3::from(boite.center);
    let h = Vec3::from(boite.half_extents);
    for x in [-1.0, 1.0] {
        for y in [-1.0, 1.0] {
            for z in [-1.0, 1.0] {
                let p = gt.transform_point(c + h * Vec3::new(x, y, z));
                *min = min.min(p);
                *max = max.max(p);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn mesurer(
    mut commands: Commands,
    edition: Res<Edition>,
    biblio: Res<bibliotheque::Catalogue>,
    mut fenetre_biblio: ResMut<bibliotheque::Etat>,
    assets: Res<AssetServer>,
    mut modeles: ResMut<decor::Modeles>,
    mut etat: ResMut<Etat>,
    prets: Query<(), With<Pret>>,
    enfants: Query<&Children>,
    parents: Query<&ChildOf>,
    noms: Query<&Name>,
    maillages: Query<(&GlobalTransform, Option<&Aabb>), With<Mesh3d>>,
) {
    let place = match edition.outil {
        Outil::PoserLigne(p) => Some(p),
        _ => None,
    };
    if etat.place != place {
        if let Some(m) = etat.attente.take() {
            commands.entity(m.racine).despawn();
        }
        *etat = Etat { place, ..default() };
        if place.is_some() {
            fenetre_biblio.ouverte = false;
        }
        if let Some(o) = place.and_then(|p| biblio.biblio.as_ref()?.objet(p)) {
            etat.modele.clone_from(&o.id);
            etat.nom.clone_from(&o.nom);
            match modeles.chemin(&biblio, &o.id) {
                Some(chemin) => {
                    let scene = assets.load(GltfAssetLabel::Scene(0).from_asset(chemin));
                    let racine = commands
                        .spawn((
                            WorldAssetRoot(scene.clone()),
                            Transform::IDENTITY,
                            Visibility::Hidden,
                        ))
                        .observe(pret)
                        .id();
                    etat.attente = Some(Mesure {
                        racine,
                        scene,
                        images_pretes: 0,
                        depuis: std::time::Instant::now(),
                    });
                }
                None => etat.emprise = Some(Err("Modèle absent ou chemin refusé.".into())),
            }
        }
    }
    let Some(m) = &mut etat.attente else { return };
    let erreur = if matches!(assets.load_state(m.scene.id()), bevy::asset::LoadState::Failed(_)) {
        Some("Impossible de charger le modèle.".to_owned())
    } else if m.depuis.elapsed().as_secs() > 30 {
        Some("Mesure du modèle trop longue : choisissez à nouveau l'objet pour réessayer.".to_owned())
    } else {
        None
    };
    if let Some(e) = erreur {
        commands.entity(m.racine).despawn();
        etat.attente = None;
        etat.emprise = Some(Err(e));
        return;
    }
    if !prets.contains(m.racine) {
        return;
    }
    m.images_pretes = m.images_pretes.saturating_add(1);
    // L'événement précède la propagation des transformations et le calcul des Aabb.
    if m.images_pretes < 3 {
        return;
    }
    let mut min = [Vec3::splat(f32::INFINITY); 2];
    let mut max = [Vec3::splat(f32::NEG_INFINITY); 2];
    for e in enfants.iter_descendants(m.racine) {
        let Ok((gt, boite)) = maillages.get(e) else {
            continue;
        };
        let Some(boite) = boite else { return };
        let collision = std::iter::once(e)
            .chain(parents.iter_ancestors(e))
            .take_while(|a| *a != m.racine)
            .any(|a| {
                noms.get(a).is_ok_and(|n| {
                    let n = n.as_str().to_ascii_lowercase();
                    n.contains("-col") || n.contains("-convcol") || n.starts_with("collision")
                })
            });
        let i = usize::from(collision);
        agrandir(&mut min[i], &mut max[i], gt, boite);
    }
    let collision = min[1].is_finite();
    let i = usize::from(collision);
    let resultat = if min[i].is_finite() && max[i].is_finite() {
        Ok(EmpriseLigne {
            min: min[i].as_dvec3().to_array(),
            max: max[i].as_dvec3().to_array(),
            collision,
        })
    } else {
        Err("Aucun maillage mesurable dans ce modèle.".into())
    };
    commands.entity(m.racine).despawn();
    etat.attente = None;
    etat.emprise = Some(resultat);
}

fn extremites(etat: &Etat, edition: &Edition) -> Option<(P2, P2)> {
    Some((etat.debut?, etat.fin.or(edition.curseur.map(|(p, _)| p))?))
}

fn calculer(etat: &Etat, edition: &Edition) -> Result<Vec<mcf_carte::ObjetDecor>, String> {
    let (a, b) = extremites(etat, edition).ok_or("Tracez un segment sur le terrain.")?;
    let emprise = etat
        .emprise
        .as_ref()
        .ok_or("Mesure du modèle en cours…")?
        .as_ref()
        .map_err(Clone::clone)?;
    ligne_objets::preparer(
        &etat.modele,
        a,
        b,
        *emprise,
        etat.axe,
        etat.inverser,
        etat.ecart(),
    )
}

#[allow(clippy::too_many_arguments)]
fn interagir(
    touches: Res<ButtonInput<KeyCode>>,
    boutons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    zone: Res<ZoneVues>,
    mut etat: ResMut<Etat>,
    mut edition: ResMut<Edition>,
    mut projet: ResMut<Projet>,
) {
    if !matches!(edition.outil, Outil::PoserLigne(_))
        || edition.conduite
        || edition.navigation
        || edition.promenade
    {
        return;
    }
    if !zone.clavier_ui && touches.just_pressed(KeyCode::Escape) {
        if etat.debut.is_some() {
            etat.debut = None;
            etat.fin = None;
            etat.appui = None;
        } else {
            edition.outil = Outil::Selection;
        }
        etat.valider = false;
        return;
    }
    let ctrl = touches.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if !zone.clavier_ui && !ctrl {
        if touches.just_pressed(KeyCode::KeyR) {
            etat.inverser = !etat.inverser;
        }
        if touches.just_pressed(KeyCode::Backspace) {
            etat.fin = None;
            etat.appui = None;
        }
    }
    let clic = boutons.just_pressed(MouseButton::Left) && !zone.souris_sur_ui && !ctrl;
    if clic && let Some((p, _)) = edition.curseur {
        if etat.debut.is_none() || etat.fin.is_some() {
            etat.debut = Some(p);
            etat.fin = None;
            etat.appui = window.cursor_position();
        } else {
            etat.fin = Some(p);
            etat.appui = None;
        }
    }
    // Un glisser de plus de 4 pixels définit les deux extrémités ; un clic seul commence le tracé à deux clics.
    if boutons.just_released(MouseButton::Left) {
        if let (Some(a), Some(b), Some((p, _))) = (etat.appui, window.cursor_position(), edition.curseur)
            && a.distance(b) > 4.0
            && !zone.souris_sur_ui
        {
            etat.fin = Some(p);
        }
        etat.appui = None;
    }
    let valider = std::mem::take(&mut etat.valider)
        || (!zone.clavier_ui && !ctrl && touches.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]));
    if valider {
        let r = match (etat.debut, etat.fin, etat.emprise.as_ref()) {
            (Some(a), Some(b), Some(Ok(emprise))) => projet.carte.poser_ligne_objets(
                &etat.modele,
                a,
                b,
                *emprise,
                etat.axe,
                etat.inverser,
                etat.ecart(),
            ),
            _ => Err(
                "Fixez le début et la fin du trait, puis attendez la mesure du modèle avant de valider."
                    .into(),
            ),
        };
        match r {
            Ok(ids) => {
                let n = ids.len();
                edition.selection = Selection::Objets(ids);
                etat.debut = None;
                etat.fin = None;
                etat.appui = None;
                projet.info(format!(
                    "{n} éléments posés en ligne. Ctrl+Z annule toute la ligne."
                ));
            }
            Err(e) => projet.echec(e),
        }
    }
}

fn panneau(mut contexts: EguiContexts, mut etat: ResMut<Etat>, mut edition: ResMut<Edition>) -> Result {
    if !matches!(edition.outil, Outil::PoserLigne(_)) {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    egui::Window::new("📏 Pose en ligne")
        .default_pos([510.0, 125.0])
        .default_width(340.0)
        .resizable(false)
        .show(ctx, |ui| {
            ui.strong(&etat.nom);
            ui.label("Tirez un trait, ou cliquez son début et sa fin.");
            ui.label("Entrée : poser · Échap : abandonner · R : inverser");
            match &etat.emprise {
                Some(Ok(e)) => {
                    ui.label(if e.collision {
                        "Espacement : boîte de collision du modèle."
                    } else {
                        "Sans collision : encombrement visuel utilisé."
                    });
                    ui.label(format!("Un élément : {:.3} m", e.longueur(etat.axe)));
                }
                Some(Err(e)) => {
                    ui.colored_label(egui::Color32::LIGHT_RED, e);
                }
                None => {
                    ui.spinner();
                    ui.label("Mesure du modèle…");
                }
            }
            ui.horizontal(|ui| {
                ui.label("Axe du modèle");
                ui.selectable_value(&mut etat.axe, AxeLigne::Automatique, "Auto");
                ui.selectable_value(&mut etat.axe, AxeLigne::X, "X");
                ui.selectable_value(&mut etat.axe, AxeLigne::Z, "Z");
            });
            ui.checkbox(&mut etat.inverser, "Inverser le côté du mur ou de la barrière");
            ui.horizontal(|ui| {
                ui.label("Disposition");
                ui.selectable_value(&mut etat.espaces, false, "Jointifs");
                if ui.selectable_label(etat.espaces, "Espacés").clicked() {
                    etat.espaces = true;
                    if etat.ecart_m == 0.0 {
                        etat.ecart_m = 1.0;
                    }
                }
            });
            if etat.espaces {
                ui.add(
                    egui::DragValue::new(&mut etat.ecart_m)
                        .range(0.0..=1000.0)
                        .speed(0.05)
                        .min_decimals(2)
                        .prefix("Espace entre objets : ")
                        .suffix(" m"),
                )
                .on_hover_text("Distance libre entre les boîtes de collision de deux éléments successifs.");
            }
            let poses = calculer(&etat, &edition);
            match &poses {
                Ok(p) => {
                    if let (Some((a, b)), Some(Ok(e))) = (extremites(&etat, &edition), &etat.emprise) {
                        let reste = (mcf_geo::distance(a, b)
                            - p.len() as f64 * e.longueur(etat.axe)
                            - p.len().saturating_sub(1) as f64 * etat.ecart())
                        .max(0.0);
                        ui.label(format!("{} éléments · fin libre : {reste:.2} m", p.len()));
                    }
                }
                Err(e) => {
                    ui.label(e);
                }
            }
            ui.label("Éléments entiers, sans étirement, posés au sol.");
            if ui
                .add_enabled(
                    poses.is_ok() && etat.fin.is_some(),
                    egui::Button::new("Valider la ligne (Entrée)"),
                )
                .clicked()
            {
                etat.valider = true;
            }
            if ui.button("Recommencer le trait").clicked() {
                etat.debut = None;
                etat.fin = None;
                etat.appui = None;
            }
            if ui.button("Terminer cet outil").clicked() {
                edition.outil = Outil::Selection;
            }
        });
    Ok(())
}

fn dessiner(
    etat: Res<Etat>,
    edition: Res<Edition>,
    mut projet: ResMut<Projet>,
    mut d3: Gizmos<GizmosDessus>,
    mut plan: Gizmos<GizmosPlanDessus>,
) {
    if !matches!(edition.outil, Outil::PoserLigne(_)) {
        return;
    }
    let Some((a, b)) = extremites(&etat, &edition) else {
        return;
    };
    let y_plan = (projet.carte.manifeste.altitude_max_m + REPERES_PLAN_M) as f32;
    let terrain = &projet.carte.derive().terrain;
    let mut reperes = Reperes {
        d3: &mut d3,
        plan: &mut plan,
        y_plan,
    };
    let sol = |p: P2| Vec3::new(p[0] as f32, (terrain.hauteur(p) + 0.1) as f32, p[1] as f32);
    reperes.arrow(sol(a), sol(b), Color::srgb(1.0, 0.8, 0.15));
    let Ok(poses) = calculer(&etat, &edition) else {
        return;
    };
    let Some(Ok(e)) = etat.emprise else { return };
    for o in poses {
        let t = decor::placement(&o, terrain.hauteur(o.position));
        let coin = |x: f64, y: f64, z: f64| t.transform_point(Vec3::new(x as f32, y as f32, z as f32));
        let bas = [
            (e.min[0], e.min[2]),
            (e.max[0], e.min[2]),
            (e.max[0], e.max[2]),
            (e.min[0], e.max[2]),
        ];
        for y in [e.min[1], e.max[1]] {
            reperes.linestrip(
                (0..=4).map(|i| {
                    let (x, z) = bas[i % 4];
                    coin(x, y, z)
                }),
                Color::srgb(0.3, 1.0, 0.5),
            );
        }
        for (x, z) in bas {
            reperes.linestrip(
                [coin(x, e.min[1], z), coin(x, e.max[1], z)],
                Color::srgb(0.3, 1.0, 0.5),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverser_la_pose_ne_tourne_pas_la_selection_precedente() {
        let mut carte =
            mcf_carte::Carte::nouvelle(mcf_carte::Manifeste::nouveau("test", 256.0)).expect("carte");
        let id = carte.poser_objet("mur", [0.0, 0.0], 17.0).expect("objet");
        let mut projet = Projet {
            carte,
            message: String::new(),
            erreur: false,
            nouvelles: Vec::new(),
        };
        let mut edition = Edition {
            outil: Outil::PoserLigne((0, 0, 0)),
            selection: Selection::Objets(vec![id]),
            ..default()
        };
        super::super::outils::tourner_90(&mut projet, &mut edition, 90.0);
        assert_eq!(projet.carte.decor[&id].cap_deg, 17.0);
    }

    #[test]
    fn boite_tient_compte_des_transformations_des_noeuds() {
        let b = Aabb {
            center: Vec3::ZERO.into(),
            half_extents: Vec3::new(2.0, 1.0, 0.2).into(),
        };
        let gt = GlobalTransform::from(
            Transform::from_xyz(3.0, 2.0, -5.0)
                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
        );
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        agrandir(&mut min, &mut max, &gt, &b);
        assert!(min.abs_diff_eq(Vec3::new(2.8, 1.0, -7.0), 1e-5));
        assert!(max.abs_diff_eq(Vec3::new(3.2, 3.0, -3.0), 1e-5));
    }
}

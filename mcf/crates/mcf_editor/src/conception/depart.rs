//! « Jouer d'ici » : choisir précisément où commencent la promenade, la conduite et la navigation.
//!
//! Clic droit **sans bouger** dans le Plan ou la 3D (un clic droit glissé reste la rotation / le déplacement de la
//! vue) : un menu s'ouvre au curseur, le point visé est marqué sur le sol (cercle et flèche du départ, dans les deux
//! vues). Choix : 🚶 se promener, 🚗 conduire, ⛵ naviguer d'ici, ou centrer la vue 3D sur ce point. Échap, un clic
//! ailleurs ou un nouveau clic droit le ferment.
//!
//! Avec des bâtiments ou des objets de décor sélectionnés, le menu propose aussi d'ajouter à la sélection les
//! éléments du même type, à l'écran ou dans un rayon autour du point cliqué (module `semblables`).
//!
//! Direction du départ : en 3D, de la caméra vers le point cliqué (on part « droit devant » ce qu'on regarde) ; dans
//! le Plan, celle de la caméra 3D.
//!
//! Les touches P, V et N utilisent la même règle : départ au point **sous la souris** s'il y en a un, sinon au point
//! visé par la caméra 3D (comportement d'avant). Rien ici n'écrit dans la carte.

use bevy::{math::ops, prelude::*, window::PrimaryWindow};
use bevy_egui::{EguiContexts, egui};
use mcf_geo::P2;

use super::{
    Edition, Projet, ZoneVues,
    camera::{Orbite, Vue, vue_sous},
    outils::{GizmosDessus, GizmosPlanDessus, REPERES_PLAN_M, Reperes},
    semblables::{self, Portee},
};

/// Un clic droit qui bouge de plus que ça (px) est un glisser de la vue, pas une demande de menu.
const SEUIL_CLIC_PX: f32 = 5.0;
/// Longueur de la flèche du départ (m).
const FLECHE_M: f32 = 8.0;

/// Point de départ d'un mode de jeu : position `(x, z)` et cap (même convention que [`Orbite::lacet`] : l'avant est
/// `(−sin cap, −cos cap)`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Depart {
    /// Position (m).
    pub position: P2,
    /// Cap (rad).
    pub cap: f32,
}

impl Depart {
    /// Position en `Vec2 (x, z)`.
    pub fn xz(&self) -> Vec2 {
        Vec2::new(self.position[0] as f32, self.position[1] as f32)
    }

    /// Direction de l'avant au sol, unitaire.
    pub fn avant(&self) -> Vec2 {
        let (s, c) = ops::sin_cos(self.cap);
        Vec2::new(-s, -c)
    }
}

/// Position de la caméra 3D (même calcul que `camera::appliquer`).
fn position_camera(o: &Orbite) -> Vec3 {
    let (s, c) = ops::sin_cos(o.lacet);
    let (ts, tc) = ops::sin_cos(o.tangage);
    o.cible + Vec3::Y * o.elevation + Vec3::new(s * tc, ts, c * tc) * o.distance
}

/// Cap de la caméra 3D vers `p` ; celui de la caméra si `p` est juste sous elle.
pub fn cap_vers(o: &Orbite, p: P2) -> f32 {
    let cam = position_camera(o).xz();
    let d = Vec2::new(p[0] as f32, p[1] as f32) - cam;
    if d.length_squared() < 1e-4 {
        o.lacet
    } else {
        ops::atan2(-d.x, -d.y)
    }
}

/// Départ d'un mode lancé : celui du menu s'il y en a un (consommé), sinon le point sous la souris, sinon le point
/// visé par la caméra 3D.
pub fn prendre(edition: &mut Edition, orbite: &Orbite) -> Depart {
    if let Some(d) = edition.depart.take() {
        return d;
    }
    if let Some((p, _)) = edition.curseur {
        let cap = match edition.vue_curseur {
            Some(Vue::Perspective) => cap_vers(orbite, p),
            _ => orbite.lacet,
        };
        return Depart { position: p, cap };
    }
    Depart {
        position: [f64::from(orbite.cible.x), f64::from(orbite.cible.z)],
        cap: orbite.lacet,
    }
}

/// Menu « Jouer d'ici ».
#[derive(Resource, Default)]
pub struct MenuDepart {
    /// Clic droit en cours : position à l'écran, point visé et vue.
    appui: Option<(Vec2, P2, f64, Vue)>,
    /// Menu ouvert : position à l'écran, départ proposé, altitude du point et vue cliquée.
    ouvert: Option<(Vec2, Depart, f64, Vue)>,
}

pub struct DepartPlugin;

impl Plugin for DepartPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuDepart>().add_systems(
            Update,
            (clic_droit, marquer)
                .chain()
                .after(super::outils::SystemesOutils)
                .in_set(crate::moteur::CARTE),
        );
    }
}

fn en_jeu(e: &Edition) -> bool {
    e.promenade || e.conduite || e.navigation
}

fn clic_droit(
    window: Single<&Window, With<PrimaryWindow>>,
    boutons: Res<ButtonInput<MouseButton>>,
    touches: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    edition: Res<Edition>,
    orbite: Res<Orbite>,
    mut menu: ResMut<MenuDepart>,
) {
    if en_jeu(&edition) {
        *menu = MenuDepart::default();
        return;
    }
    if touches.just_pressed(KeyCode::Escape) {
        menu.ouvert = None;
    }
    let curseur = window.cursor_position();
    if boutons.just_pressed(MouseButton::Right) {
        menu.ouvert = None;
        let vue = curseur.and_then(|c| vue_sous(c, &zone, edition.disposition));
        menu.appui = match (curseur, vue, edition.curseur) {
            (Some(c), Some(v), Some((p, h))) => Some((c, p, h, v)),
            _ => None,
        };
    }
    if boutons.just_released(MouseButton::Right)
        && let Some((depart_ecran, p, h, vue)) = menu.appui.take()
        && curseur.is_some_and(|c| c.distance(depart_ecran) <= SEUIL_CLIC_PX)
    {
        let cap = match vue {
            Vue::Perspective => cap_vers(&orbite, p),
            Vue::Plan => orbite.lacet,
        };
        menu.ouvert = Some((depart_ecran, Depart { position: p, cap }, h, vue));
    }
}

/// Repère du départ proposé, dans le Plan et la 3D.
fn marquer(
    menu: Res<MenuDepart>,
    projet: Res<Projet>,
    mut d3: Gizmos<GizmosDessus>,
    mut plan: Gizmos<GizmosPlanDessus>,
) {
    let Some((_, depart, h, _)) = menu.ouvert else {
        return;
    };
    let mut r = Reperes {
        d3: &mut d3,
        plan: &mut plan,
        y_plan: (projet.carte.manifeste.altitude_max_m + REPERES_PLAN_M) as f32,
    };
    let c = Color::srgb(0.2, 1.0, 0.45);
    let p = depart.xz().extend(h as f32 + 0.15).xzy();
    let a_plat = Isometry3d::new(p, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
    r.circle(a_plat, 1.5, c);
    r.circle(a_plat, 0.3, c);
    r.arrow(p, p + depart.avant().extend(0.0).xzy() * FLECHE_M, c);
}

/// Menu au curseur (passe egui, après l'interface : il passe devant les panneaux).
pub fn menu(
    mut contexts: EguiContexts,
    mut menu: ResMut<MenuDepart>,
    mut edition: ResMut<Edition>,
    mut zone: ResMut<ZoneVues>,
    mut orbite: ResMut<Orbite>,
    mut demande: ResMut<semblables::Demande>,
    projet: Res<Projet>,
) -> Result {
    let Some((ecran, depart, h, vue)) = menu.ouvert else {
        return Ok(());
    };
    let semblables = semblables::possible(&edition.selection);
    let ctx = contexts.ctx_mut()?;
    let mer = projet.carte.manifeste.niveau_eau_m.is_some();
    let mut choix = None;
    let reponse = egui::Area::new(egui::Id::new("menu_jouer_d_ici"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(ecran.x, ecran.y))
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_min_width(170.0);
                ui.label(
                    egui::RichText::new(format!(
                        "x {:.0}  z {:.0}  · {:.1} m",
                        depart.position[0], depart.position[1], h
                    ))
                    .weak()
                    .small(),
                );
                ui.separator();
                if ui.button("🚶 Se promener ici").clicked() {
                    choix = Some('p');
                }
                if ui.button("🚗 Conduire d'ici").clicked() {
                    choix = Some('v');
                }
                let bateau = ui.add_enabled(mer, egui::Button::new("⛵ Naviguer d'ici"));
                let bateau = if mer {
                    bateau.on_hover_text("Le navire est mis à l'eau au plus près de ce point.")
                } else {
                    bateau.on_disabled_hover_text("La carte n'a pas de mer.")
                };
                if bateau.clicked() {
                    choix = Some('n');
                }
                ui.separator();
                if ui.button("🎯 Centrer la vue 3D ici").clicked() {
                    choix = Some('c');
                }
                if semblables {
                    ui.separator();
                    ui.label(egui::RichText::new("Sélectionner les mêmes").small().weak());
                    if ui
                        .button("▣ Visibles à l'écran")
                        .on_hover_text(
                            "Ajoute à la sélection les éléments du même type (même modèle, même fiche) visibles                              dans cette vue.",
                        )
                        .clicked()
                    {
                        demande.0 = Some(Portee::Ecran(vue));
                        choix = Some('s');
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .button("◎ Dans un rayon de")
                            .on_hover_text("Autour du point cliqué, mesuré au sol.")
                            .clicked()
                        {
                            demande.0 = Some(Portee::Rayon {
                                centre: depart.position,
                                rayon: edition.rayon_semblables,
                            });
                            choix = Some('s');
                        }
                        ui.add(
                            egui::DragValue::new(&mut edition.rayon_semblables)
                                .range(1.0..=2_000.0)
                                .speed(1.0)
                                .fixed_decimals(0)
                                .suffix(" m"),
                        );
                    });
                }
            });
        })
        .response;
    // Le clic sur le menu ne doit pas atteindre la carte (sélection, tracé).
    if ctx.is_pointer_over_egui() {
        zone.souris_sur_ui = true;
    }
    let ailleurs = ctx.input(|i| i.pointer.any_pressed())
        && !ctx
            .pointer_interact_pos()
            .is_some_and(|p| reponse.rect.contains(p));
    match choix {
        Some('s') => menu.ouvert = None,
        Some('c') => {
            orbite.cible = depart.xz().extend(h as f32).xzy();
            orbite.lacet = depart.cap;
            menu.ouvert = None;
        }
        Some(m) => {
            edition.depart = Some(depart);
            match m {
                'p' => edition.promenade = true,
                'v' => edition.conduite = true,
                _ => edition.navigation = true,
            }
            menu.ouvert = None;
        }
        None if ailleurs => menu.ouvert = None,
        None => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orbite(cible: Vec3, lacet: f32) -> Orbite {
        Orbite {
            cible,
            distance: 100.0,
            lacet,
            tangage: 0.5,
            elevation: 0.0,
        }
    }

    #[test]
    fn le_point_vise_au_centre_garde_le_cap_de_la_camera() {
        for lacet in [0.0, 0.6, -2.0, 3.0] {
            let o = orbite(Vec3::new(50.0, 10.0, -20.0), lacet);
            let cap = cap_vers(&o, [50.0, -20.0]);
            let d = Depart {
                position: [0.0, 0.0],
                cap,
            };
            let attendu = Depart {
                position: [0.0, 0.0],
                cap: lacet,
            };
            assert!(d.avant().distance(attendu.avant()) < 1e-4, "lacet {lacet}");
        }
    }

    #[test]
    fn un_point_a_droite_donne_un_depart_vers_la_droite() {
        // Lacet 0 : caméra au sud (+Z) de la cible, avant vers le nord (−Z), droite = +X.
        let o = orbite(Vec3::ZERO, 0.0);
        let d = Depart {
            position: [30.0, 0.0],
            cap: cap_vers(&o, [30.0, 0.0]),
        };
        let a = d.avant();
        assert!(a.x > 0.2 && a.y < 0.0, "{a:?}");
    }

    #[test]
    fn sans_menu_ni_souris_on_part_du_point_vise_par_la_camera() {
        let o = orbite(Vec3::new(12.0, 3.0, 7.0), 1.0);
        let mut e = Edition {
            curseur: None,
            ..default()
        };
        let d = prendre(&mut e, &o);
        assert_eq!(d.position, [12.0, 7.0]);
        assert_eq!(d.cap, 1.0);
    }

    #[test]
    fn le_depart_du_menu_passe_avant_la_souris_et_n_est_pris_qu_une_fois() {
        let o = orbite(Vec3::ZERO, 0.0);
        let mut e = Edition {
            curseur: Some(([5.0, 5.0], 0.0)),
            vue_curseur: Some(Vue::Plan),
            depart: Some(Depart {
                position: [100.0, 200.0],
                cap: 0.5,
            }),
            ..default()
        };
        assert_eq!(prendre(&mut e, &o).position, [100.0, 200.0]);
        assert_eq!(prendre(&mut e, &o).position, [5.0, 5.0]);
    }
}

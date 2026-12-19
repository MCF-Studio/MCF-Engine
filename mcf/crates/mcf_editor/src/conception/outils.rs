//! Interaction : point de la carte sous la souris, outils de chaque étape, raccourcis, repères visuels (gizmos).
//!
//! Toutes les commandes passent par l'API de `mcf_carte` (une étape d'historique par geste, validation avant
//! d'appliquer). Un glisser n'écrit rien avant le relâchement : une seule annulation par geste.

use std::path::PathBuf;

use bevy::{
    camera::visibility::RenderLayers,
    math::{DVec3, Vec3A},
    prelude::*,
    window::PrimaryWindow,
};
use mcf_carte::{Carte, Id, relief::Pinceau};
use mcf_geo::{P2, polygone};

use super::{
    COUCHE_3D, COUCHE_PLAN, CibleGlisse, Disposition, Edition, Etape, FACTEUR_FIN, Glisse, Outil, Projet,
    SEUIL_GLISSER_PX, Selection, ZoneVues,
    calques::{Calques, Categorie, Filtre},
    camera::{Vue, vue_sous},
};

/// Repères visibles seulement dans le Plan.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct GizmosPlan;

/// Repères visibles seulement dans la 3D.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct Gizmos3d;

/// Repères de la 3D toujours au premier plan (sélection, tracé en cours), posés sur le terrain.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct GizmosDessus;

/// Les mêmes repères dans le Plan, à plat au-dessus de tout (voir [`Reperes`]).
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct GizmosPlanDessus;

/// Altitude des repères dans le Plan, au-dessus de l'altitude maximale : au-dessus des calques (+10 à +18 m), du
/// voile des quartiers (+20 m), des routes (+30 m) et du bâti (+34 m) du Plan (`scene`), qui les cachaient.
pub const REPERES_PLAN_M: f64 = 45.0;

/// Repères de sélection et de tracé, dessinés deux fois : dans la 3D aux points donnés (sur le terrain), dans le
/// Plan aux mêmes `(x, z)` mais à l'altitude `y_plan`. En vue verticale, l'altitude ne change pas la place à
/// l'écran, seulement ce qui passe devant.
pub struct Reperes<'a, 'w, 's, 'w2, 's2> {
    /// Groupe de la 3D.
    pub d3: &'a mut Gizmos<'w, 's, GizmosDessus>,
    /// Groupe du Plan.
    pub plan: &'a mut Gizmos<'w2, 's2, GizmosPlanDessus>,
    /// Altitude des repères dans le Plan.
    pub y_plan: f32,
}

impl Reperes<'_, '_, '_, '_, '_> {
    /// Polyligne.
    pub fn linestrip(&mut self, pts: impl IntoIterator<Item = Vec3>, c: Color) {
        let pts: Vec<Vec3> = pts.into_iter().collect();
        let y = self.y_plan;
        self.plan.linestrip(pts.iter().map(|p| p.with_y(y)), c);
        self.d3.linestrip(pts, c);
    }

    /// Cercle (l'isométrie donne son centre et son plan).
    pub fn circle(&mut self, iso: Isometry3d, rayon: f32, c: Color) {
        let mut a_plat = iso;
        a_plat.translation.y = self.y_plan;
        self.plan.circle(a_plat, rayon, c);
        self.d3.circle(iso, rayon, c);
    }

    /// Flèche.
    pub fn arrow(&mut self, de: Vec3, vers: Vec3, c: Color) {
        let y = self.y_plan;
        self.plan.arrow(de.with_y(y), vers.with_y(y), c);
        self.d3.arrow(de, vers, c);
    }
}

pub struct OutilsPlugin;

/// Systèmes d'interaction (souris, clavier, repères) : les autres modules s'exécutent après.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SystemesOutils;

impl Plugin for OutilsPlugin {
    fn build(&self, app: &mut App) {
        app.init_gizmo_group::<GizmosPlan>()
            .init_gizmo_group::<Gizmos3d>()
            .init_gizmo_group::<GizmosDessus>()
            .init_gizmo_group::<GizmosPlanDessus>()
            .add_systems(
                OnEnter(crate::moteur::Module::Carte),
                regler_gizmos.in_set(crate::moteur::Preparation::Principale),
            )
            .add_systems(
                Update,
                (souris, clavier, dessiner, dessiner_pentes)
                    .chain()
                    .in_set(SystemesOutils)
                    .in_set(crate::moteur::CARTE),
            );
    }
}

fn regler_gizmos(mut store: ResMut<GizmoConfigStore>) {
    let (c, _) = store.config_mut::<GizmosPlan>();
    c.render_layers = RenderLayers::layer(COUCHE_PLAN);
    c.line.width = 1.0;
    let (c, _) = store.config_mut::<Gizmos3d>();
    c.render_layers = RenderLayers::layer(COUCHE_3D);
    c.line.width = 2.0;
    let (c, _) = store.config_mut::<GizmosPlanDessus>();
    c.render_layers = RenderLayers::layer(COUCHE_PLAN);
    c.depth_bias = -1.0;
    c.line.width = 2.5;
    let (c, _) = store.config_mut::<GizmosDessus>();
    c.render_layers = RenderLayers::layer(COUCHE_3D);
    c.depth_bias = -1.0;
    c.line.width = 2.5;
}

/// Rayon du curseur (origine, direction) en double précision, sans l'arrondi f32 des grandes coordonnées.
///
/// `Camera::viewport_to_world` rend une origine en f32 : vers 16 km du centre (bord d'une carte de 32 km), deux f32
/// voisins sont à ~1 mm, et l'origine du rayon saute d'un cran à l'autre quand le curseur bouge (le point visé
/// reste collé à une grille millimétrique). Le rayon est donc calculé relatif à la caméra (petits nombres, précis),
/// puis la position de la caméra est ajoutée en f64. Cette position reste un f32, mais elle ne change pas pendant un
/// glisser : l'écart entre deux points visés est exact au micromètre.
pub fn rayon_precis(camera: &Camera, gt: &GlobalTransform, curseur: Vec2) -> Option<(DVec3, DVec3)> {
    let mut a = gt.affine();
    let position = Vec3::from(a.translation);
    a.translation = Vec3A::ZERO;
    let r = camera
        .viewport_to_world(&GlobalTransform::from(Mat4::from(a)), curseur)
        .ok()?;
    Some((position.as_dvec3() + r.origin.as_dvec3(), r.direction.as_dvec3()))
}

/// Point de la carte visé par le curseur dans une vue, et son altitude (terrain final).
fn viser(
    vue: Vue,
    camera: &Camera,
    gt: &GlobalTransform,
    curseur: Vec2,
    carte: &mut Carte,
) -> Option<(P2, f64)> {
    let (o, d) = rayon_precis(camera, gt, curseur)?;
    let manifeste_contient = |p: P2, c: &Carte| c.manifeste.contient(p);
    match vue {
        Vue::Plan => {
            let p = [o.x, o.z];
            if !manifeste_contient(p, carte) {
                return None;
            }
            let h = carte.derive().terrain.hauteur(p);
            Some((p, h))
        }
        Vue::Perspective => {
            let manifeste = carte.manifeste.clone();
            let terrain = &carte.derive().terrain;
            let dessous = |t: f64| {
                let q = o + d * t;
                q.y <= terrain.hauteur([q.x, q.z])
            };
            // Marche à pas de 2 m puis dichotomie : précis au centimètre.
            let (mut t0, mut t) = (0.0, 0.0);
            while t < 30_000.0 {
                if dessous(t) {
                    let mut t1 = t;
                    for _ in 0..24 {
                        let m = (t0 + t1) * 0.5;
                        if dessous(m) {
                            t1 = m;
                        } else {
                            t0 = m;
                        }
                    }
                    let q = o + d * t1;
                    let p = [q.x, q.z];
                    return manifeste.contient(p).then(|| (p, terrain.hauteur(p)));
                }
                t0 = t;
                t += 2.0f64.max(t * 0.002);
            }
            None
        }
    }
}

/// Affectation ou zone libre qui contient `p`.
pub fn quartier_en(carte: &mut Carte, p: P2) -> Option<Id> {
    let affectations = carte.quartiers.affectations.clone();
    let zones = carte.quartiers.zones.clone();
    let d = carte.derive();
    if let Some(i) = mcf_carte::ilots::ilot_en(&d.ilots, p)
        && let Some((id, _)) = affectations
            .iter()
            .find(|(_, a)| polygone::contient(&i.contour, a.repere))
    {
        return Some(*id);
    }
    zones
        .iter()
        .find(|(_, z)| polygone::contient(&z.polygone, p))
        .map(|(id, _)| *id)
}

/// Objet de décor le plus proche de `p`, à `rayon` m au plus.
pub fn objet_en(carte: &Carte, p: P2, rayon: f64) -> Option<Id> {
    carte
        .decor
        .iter()
        .map(|(id, o)| (*id, mcf_geo::distance(o.position, p)))
        .filter(|(_, d)| *d <= rayon)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

fn batiment_en(carte: &Carte, p: P2) -> Option<Id> {
    carte
        .batiments
        .iter()
        .find(|(_, b)| polygone::contient(&b.empreinte, p))
        .map(|(id, _)| *id)
}

/// Bâtiment sous le curseur : dans le Plan, celui dont l'empreinte contient `p` ; en 3D, le premier mur ou toit
/// touché par le rayon de la caméra avant le sol (`p`, `h` : point du sol visé).
fn batiment_sous_curseur(
    carte: &mut Carte,
    p: P2,
    h: f64,
    vue: Option<Vue>,
    camera: Option<(&Vue, &Camera, &GlobalTransform)>,
    curseur: Option<Vec2>,
) -> Option<Id> {
    let rayon = match (vue, camera, curseur) {
        (Some(Vue::Perspective), Some((_, cam, gt)), Some(c)) => cam.viewport_to_world(gt, c).ok(),
        _ => None,
    };
    let Some(rayon) = rayon else {
        return batiment_en(carte, p);
    };
    let o = rayon.origin.as_dvec3();
    let d = rayon.direction.as_dvec3();
    let t_sol = (bevy::math::DVec3::new(p[0], h, p[1]) - o).length();
    batiment_vise(carte, o, d, t_sol + 0.5).or_else(|| batiment_en(carte, p))
}

/// Premier bâtiment (prisme de son empreinte, du point le plus bas du sol sous lui jusqu'au toit, comme le maillage
/// de la scène) touché par le rayon `o + t·d` avec `t ≤ t_max`.
fn batiment_vise(carte: &mut Carte, o: bevy::math::DVec3, d: bevy::math::DVec3, t_max: f64) -> Option<Id> {
    let (o2, d2) = ([o.x, o.z], [d.x, d.z]);
    let croix = |a: P2, b: P2| a[0] * b[1] - a[1] * b[0];
    // 1. Candidats en 2D : l'empreinte croise la trace horizontale du rayon (sans le relief).
    let fin = [o2[0] + d2[0] * t_max, o2[1] + d2[1] * t_max];
    let (bmin, bmax) = (
        [o2[0].min(fin[0]), o2[1].min(fin[1])],
        [o2[0].max(fin[0]), o2[1].max(fin[1])],
    );
    let candidats: Vec<(Id, Vec<P2>, f64, f64)> = carte
        .batiments
        .iter()
        .filter(|(_, b)| {
            let (a, c) = polygone::englobant(&b.empreinte);
            !(c[0] < bmin[0] || bmax[0] < a[0] || c[1] < bmin[1] || bmax[1] < a[1])
        })
        .map(|(id, b)| (*id, b.empreinte.clone(), b.hauteur(), b.decalage_y_m))
        .collect();
    let terrain = &carte.derive().terrain;
    let mut meilleur: Option<(f64, Id)> = None;
    for (id, e, hauteur, decalage) in candidats {
        if e.len() < 3 {
            continue;
        }
        let bas = e
            .iter()
            .map(|q| terrain.hauteur(*q))
            .fold(f64::INFINITY, f64::min)
            - 0.3
            + decalage.min(0.0);
        let centre = polygone::centroide(&e);
        let haut = terrain.hauteur(centre).max(bas + 0.3) + decalage + hauteur;
        // Tranche verticale [bas, haut].
        let (mut ta, mut tb) = if d.y.abs() < 1e-9 {
            if (bas..=haut).contains(&o.y) {
                (0.0, t_max)
            } else {
                continue;
            }
        } else {
            let (t1, t2) = ((bas - o.y) / d.y, (haut - o.y) / d.y);
            (t1.min(t2), t1.max(t2))
        };
        ta = ta.max(0.0);
        tb = tb.min(t_max);
        if ta > tb {
            continue;
        }
        let point = |t: f64| [o2[0] + d2[0] * t, o2[1] + d2[1] * t];
        let mut t_entree = polygone::contient(&e, point(ta)).then_some(ta);
        for k in 0..e.len() {
            let (a, b) = (e[k], e[(k + 1) % e.len()]);
            let ab = [b[0] - a[0], b[1] - a[1]];
            let den = croix(d2, ab);
            if den.abs() < 1e-12 {
                continue;
            }
            let ao = [a[0] - o2[0], a[1] - o2[1]];
            let (t, s) = (croix(ao, ab) / den, croix(ao, d2) / den);
            if (0.0..=1.0).contains(&s) && (ta..=tb).contains(&t) && t_entree.is_none_or(|x| t < x) {
                t_entree = Some(t);
            }
        }
        if let Some(t) = t_entree
            && meilleur.is_none_or(|(m, _)| t < m)
        {
            meilleur = Some((t, id));
        }
    }
    meilleur.map(|(_, id)| id)
}

/// Enregistre le projet (dossier courant, sinon le chemin saisi, qui doit être neuf ou vide).
pub fn enregistrer(projet: &mut Projet, edition: &Edition) {
    let chemin = edition.chemin.trim();
    let cible = match (&projet.carte.dossier, chemin.is_empty()) {
        (Some(_), _) => None,
        (None, false) => Some(PathBuf::from(chemin)),
        (None, true) => {
            projet.echec("Indiquez d'abord un dossier de projet (neuf ou vide) dans « Fichier ».");
            return;
        }
    };
    let r = projet.carte.enregistrer(cible.as_deref());
    let dossier = projet.carte.dossier.clone();
    projet.resultat_succes("Carte enregistrée", r, |()| match dossier {
        Some(d) => format!("Enregistré dans {}.", d.display()),
        None => "Enregistré.".into(),
    });
}

/// Supprime la sélection (une seule étape d'historique).
pub fn supprimer(projet: &mut Projet, edition: &mut Edition) {
    if let Selection::Troncon(id) = edition.selection
        && projet.carte.reseau.troncons.get(&id).is_some_and(|t| t.verrou)
    {
        projet.echec("Déverrouillez la route avant de la supprimer.");
        return;
    }
    let sel = std::mem::take(&mut edition.selection);
    let r = match &sel {
        Selection::Rien => return,
        Selection::Batiments(ids) => projet.carte.modifier("Supprimer des bâtiments", |tx| {
            let mut n = 0;
            for id in ids {
                n += usize::from(tx.retirer_batiment(*id).is_some());
            }
            Ok(format!("{n} bâtiment(s) supprimé(s)."))
        }),
        Selection::Plante(visee) => {
            let mut v = projet.carte.vegetation.clone();
            match &visee.cible {
                mcf_vegetation::CiblePlante::Posee(id) => v.retouches.posees.retain(|q| q.id != *id),
                mcf_vegetation::CiblePlante::Tiree(cle) => {
                    v.retouches.retirees.insert(cle.clone());
                }
            }
            let [x, z] = visee.plante.position_m();
            let p = [f64::from(x), f64::from(z)];
            if v.retouches.retirees.len() > mcf_vegetation::retouche::MAX_RETIREES {
                Err("trop de plantes retirées dans la carte".to_string())
            } else {
                edition.nature_deplacements.push((p, p));
                projet
                    .carte
                    .remplacer_vegetation(v)
                    .map(|()| "Plante supprimée.".to_string())
            }
        }
        Selection::Objets(ids) => projet
            .carte
            .supprimer_objets(ids)
            .map(|n| format!("{n} objet(s) supprimé(s) (les objets verrouillés restent).")),
        Selection::Troncon(id) => projet.carte.modifier("Supprimer un tronçon", |tx| {
            if tx.reseau().supprimer_troncon(*id) {
                Ok("Tronçon supprimé.".to_string())
            } else {
                Err("tronçon introuvable".into())
            }
        }),
        Selection::LigneElectrique(id) => projet.carte.modifier("Supprimer une ligne électrique", |tx| {
            if tx.reseau().lignes_electriques.remove(id).is_some() {
                Ok("Ligne électrique supprimée.".to_string())
            } else {
                Err("ligne électrique introuvable".into())
            }
        }),
        Selection::Marqueur(id) => projet.carte.modifier("Supprimer un marqueur", |tx| {
            tx.paysage()
                .marqueurs
                .remove(id)
                .map(|_| "Marqueur supprimé.".to_string())
                .ok_or_else(|| "marqueur introuvable".to_string())
        }),
        Selection::Riviere(id) => projet.carte.modifier("Supprimer une rivière", |tx| {
            tx.paysage()
                .rivieres
                .remove(id)
                .map(|_| "Rivière supprimée (le terrain d'origine revient).".to_string())
                .ok_or_else(|| "rivière introuvable".to_string())
        }),
        Selection::Grotte(id) => projet.carte.modifier("Supprimer une grotte", |tx| {
            tx.paysage()
                .grottes
                .remove(id)
                .map(|_| "Grotte supprimée (le terrain est refermé).".to_string())
                .ok_or_else(|| "grotte introuvable".to_string())
        }),
        Selection::Quartier(id) => projet.carte.modifier("Retirer un quartier", |tx| {
            let q = tx.quartiers();
            if q.affectations.remove(id).is_some() || q.zones.remove(id).is_some() {
                Ok("Quartier retiré (ses bâtiments restent, à supprimer à part).".to_string())
            } else {
                Err("quartier introuvable".into())
            }
        }),
    };
    projet.resultat(r, |m| m);
}

/// Termine le tracé ou la zone en cours.
pub fn terminer(projet: &mut Projet, edition: &mut Edition, sans_accroche: bool) {
    let points = std::mem::take(&mut edition.points);
    match edition.outil {
        Outil::Tracer if points.len() >= 2 => {
            let accroche = if edition.accroche && !sans_accroche {
                mcf_carte::carte_de_test::ACCROCHE_M
            } else {
                0.0
            };
            let r = projet.carte.tracer_route(edition.classe, &points, accroche);
            let classe = edition.classe.nom();
            projet.resultat(r, |ids| format!("{classe} tracée ({} tronçon(s)).", ids.len()));
        }
        Outil::LigneElectrique if points.len() >= 2 => {
            let r = projet.carte.modifier("Ligne électrique", |tx| {
                let (reseau, manifeste) = tx.reseau_et_manifeste();
                reseau.tracer_ligne_electrique(&points, manifeste)
            });
            projet.resultat(r, |_| "Ligne électrique tracée.".into());
        }
        Outil::ZoneSol(surface) if points.len() >= 3 => {
            let r = projet.carte.peindre_zone(surface, &points, edition.sol_fondu);
            let nom = surface.map_or("gommée", mcf_carte::peinture::Surface::nom);
            projet.resultat(r, |()| format!("Zone de sol : {nom}."));
        }
        Outil::ZoneLibre if points.len() >= 3 => {
            if !polygone::est_simple(&points) {
                projet.echec("Zone refusée : ses bords se croisent.");
                return;
            }
            let r = projet
                .carte
                .ajouter_zone(points, edition.famille, edition.densite);
            projet.resultat(r, |_| "Zone libre ajoutée. Outil « Lotir » pour la bâtir.".into());
        }
        Outil::Riviere if points.len() >= 2 => {
            let r = projet
                .carte
                .tracer_riviere(&points, edition.largeur_riviere, edition.profondeur_riviere);
            if let Ok(id) = r {
                edition.selection = Selection::Riviere(id);
            }
            projet.resultat(r, |_| {
                "Rivière tracée : lit creusé, cascades aux chutes raides. Outil « Cascade » pour en poser une.".into()
            });
        }
        Outil::Grotte if points.len() >= 2 => {
            let genre = edition.genre_souterrain;
            let profondeur = edition
                .souterrain_enterre
                .then_some(edition.profondeur_souterrain);
            let r = projet.carte.creuser_grotte(
                &points,
                genre,
                (edition.largeur_grotte, edition.hauteur_grotte),
                profondeur,
            );
            if let Ok(id) = r {
                edition.selection = Selection::Grotte(id);
            }
            projet.resultat(r, |_| match profondeur {
                None => format!(
                    "{} creusé(e) : entrée percée au premier point, sols réglables dans l'inspecteur.",
                    genre.nom()
                ),
                Some(p) => format!("{} enterré(e) à {p:.0} m sous le terrain.", genre.nom()),
            });
        }
        Outil::Tracer
        | Outil::ZoneLibre
        | Outil::ZoneSol(_)
        | Outil::LigneElectrique
        | Outil::Riviere
        | Outil::Grotte
            if !points.is_empty() =>
        {
            edition.points = points;
            projet.echec("Il manque des points (route, ligne, rivière, grotte : 2, zone : 3).");
        }
        // Mesure : rien n'est écrit ; les points restent affichés, figés.
        Outil::Mesurer => {
            edition.mesure_figee = points.len() >= 2;
            edition.points = points;
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn souris(
    window: Single<&Window, With<PrimaryWindow>>,
    boutons: Res<ButtonInput<MouseButton>>,
    touches: Res<ButtonInput<KeyCode>>,
    temps: Res<Time>,
    zone: Res<ZoneVues>,
    cameras: Query<(&Vue, &Camera, &GlobalTransform)>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
    mut orbite: ResMut<super::camera::Orbite>,
    catalogue: Res<super::modeles::Catalogue>,
    biblio: Res<super::bibliotheque::Catalogue>,
    calques: Res<Calques>,
    // Vue où le glisser en cours a commencé (`Some(None)` : hors des vues).
    mut vue_glisse: Local<Option<Option<Vue>>>,
    // Glisser en cours : curseur à l'écran et point visé au sol à l'image précédente, tels quels (mouvement fin).
    mut brut: Local<(Option<Vec2>, Option<P2>)>,
    mut index: ResMut<super::accroche::IndexAccroche>,
    nature: Res<mcf_monde::rendu::nature::SourceNature>,
) {
    // À bord, les clics règlent la promenade, pas le document de carte sous la mer.
    if edition.promenade && edition.navigation {
        projet.carte.fin_trait();
        edition.curseur = None;
        edition.vue_curseur = None;
        edition.glisse = None;
        edition.plan_pinceau = None;
        return;
    }
    let ctrl = touches.pressed(KeyCode::ControlLeft) || touches.pressed(KeyCode::ControlRight);
    let alt = touches.pressed(KeyCode::AltLeft) || touches.pressed(KeyCode::AltRight);
    let maj = touches.pressed(KeyCode::ShiftLeft) || touches.pressed(KeyCode::ShiftRight);
    let curseur = window.cursor_position();
    let vue = curseur.and_then(|c| vue_sous(c, &zone, edition.disposition));
    let camera = vue.and_then(|v| cameras.iter().find(|(x, ..)| **x == v));
    edition.curseur = match (curseur, camera) {
        (Some(c), Some((v, cam, gt))) => viser(*v, cam, gt, c, &mut projet.carte),
        _ => None,
    };
    edition.vue_curseur = edition.curseur.and(vue);
    // Aimant géométrique (S2 a) : point visé sous le curseur, pour les outils de tracé et le glisser d'un point.
    edition.aimant_vise = None;
    let px_aimant = edition.aimant.tolerance_geo_px(alt);
    if aimante(&edition)
        && px_aimant > 0.0
        && let (Some((p, _)), Some((_, cam, gt)), Some(c)) = (edition.curseur, camera, curseur)
    {
        let debut = std::time::Instant::now();
        index.suivre(&projet.carte);
        let tolerance = marge_px_m(&mut projet, p, Some((cam, gt, c)), px_aimant);
        let mut segments =
            index.segments_autour(p, tolerance, |cat| vue.is_none_or(|v| calques.visible(cat, v)));
        // Un point glissé n'est pas attiré par sa propre place de départ (ni par les bords qui le touchent).
        if let Some(g) = edition.glisse {
            segments.retain(|s| s[0] != g.depart && s[1] != g.depart);
        }
        edition.aimant_vise = super::accroche::accrocher(p, &segments, tolerance).map(|a| (a, tolerance));
        index.noter(debut.elapsed(), segments.len());
    }
    // Point du tronçon sélectionné sous le curseur : surligné par `dessiner`, pris au clic par `selectionner`.
    let troncon = match edition.selection {
        Selection::Troncon(id) => Some(id),
        _ => None,
    };
    edition.poignee_survolee = match (troncon, camera, curseur) {
        (Some(id), Some((_, cam, gt)), Some(c)) => {
            let carte = &mut projet.carte;
            let controle = carte
                .reseau
                .troncons
                .get(&id)
                .filter(|t| !t.verrou)
                .and_then(|t| carte.reseau.controle(t))
                .map(|(pts, _)| pts);
            controle.and_then(|pts| poignee_sous_curseur(&pts, &carte.derive().terrain, cam, gt, c))
        }
        _ => None,
    };
    // Coup de pinceau en 3D : on vise le plan horizontal pris au début du geste.
    let pinceau = matches!(edition.outil, Outil::Pinceau(_)) && boutons.pressed(MouseButton::Left);
    match (pinceau, edition.plan_pinceau, curseur, camera) {
        (true, None, _, Some((Vue::Perspective, ..))) => {
            edition.plan_pinceau = edition.curseur.map(|(_, h)| h)
        }
        (true, Some(y), Some(c), Some((Vue::Perspective, cam, gt))) => {
            if let Some((o, d)) = rayon_precis(cam, gt, c)
                && d.y.abs() > 1e-6
            {
                let q = o + d * ((y - o.y) / d.y);
                let p = [q.x, q.z];
                if projet.carte.manifeste.contient(p) {
                    let h = projet.carte.derive().terrain.hauteur(p);
                    edition.curseur = Some((p, h));
                }
            }
        }
        (false, ..) => edition.plan_pinceau = None,
        _ => {}
    }

    // Fin d'un geste de sculpture : une seule étape d'historique.
    if boutons.just_released(MouseButton::Left) {
        projet.carte.fin_trait();
    }

    // Glisser en cours.
    if let Some(mut g) = edition.glisse {
        // Fin dès que le bouton n'est plus enfoncé : un relâchement au-dessus d'un panneau (capté par egui) ou hors
        // de la fenêtre ne doit pas laisser le glisser actif.
        if !boutons.pressed(MouseButton::Left) {
            edition.glisse = None;
            let origine = vue_glisse.take().flatten().or(vue);
            if let CibleGlisse::Rectangle { ajouter } = g.cible {
                let cam = origine
                    .and_then(|v| cameras.iter().find(|(x, ..)| **x == v))
                    .map(|(_, cam, gt)| (cam, gt));
                let filtre = calques.filtre(origine);
                let geste = if g.ecran[0].distance(g.ecran[1]) >= SEUIL_RECTANGLE_PX {
                    "rectangle"
                } else {
                    "clic au sol"
                };
                let debut = std::time::Instant::now();
                fin_rectangle(&mut projet, &mut edition, g, ajouter, cam, filtre);
                journal_selection(geste, debut, &projet, &edition);
                return;
            }
            if matches!(edition.selection, Selection::Plante(_)) {
                deplacer_plante(&mut projet, &mut edition, g, alt);
            } else {
                appliquer_glisse(&mut projet, &edition, g, alt);
            }
            // Un tronçon retracé (croisements) change d'identifiant : on ne garde pas une sélection vers le vide.
            nettoyer_selection(&projet, &mut edition);
            return;
        }
        // Le point ne suit le curseur que dans la vue où le glisser a commencé : passé dans l'autre vue, la même
        // position d'écran vise un autre point (et la caméra 3D qui bouge le déplacerait tout seul).
        let origine = *vue_glisse.get_or_insert(vue);
        if vue.is_some() && vue == origine {
            let point = edition
                .aimant_vise
                .map(|(a, _)| a.point)
                .or(edition.curseur.map(|(p, _)| p));
            suivre_curseur(&mut g, &mut brut, curseur, point, maj);
            // Aimant géométrique du déplacement (S2 b) : un sommet de l'empreinte (ou la position d'un objet) va sur
            // une cible proche ; sinon les crans habituels.
            g.accroche = None;
            let px_aimant = edition.aimant.tolerance_geo_px(alt);
            if let (Some(axe), true, Some((_, cam, gt)), Some(c)) =
                (axe_accroche(&g), g.bouge && px_aimant > 0.0, camera, curseur)
            {
                let points = points_deplaces(&projet.carte, &edition.selection);
                if !points.is_empty() && points.len() <= MAX_POINTS_ACCROCHE {
                    let debut = std::time::Instant::now();
                    index.suivre(&projet.carte);
                    let tolerance = marge_px_m(&mut projet, g.actuel, Some((cam, gt, c)), px_aimant);
                    let brut_m = [g.actuel[0] - g.depart[0], g.actuel[1] - g.depart[1]];
                    let mut segments = Vec::new();
                    for v in &points {
                        segments.extend(index.segments_autour(
                            [v[0] + brut_m[0], v[1] + brut_m[1]],
                            tolerance,
                            |cat| origine.is_none_or(|o| calques.visible(cat, o)),
                        ));
                    }
                    // Les bords de la sélection elle-même n'attirent pas (ils bougent avec elle).
                    let propres: std::collections::HashSet<[u64; 2]> =
                        points.iter().map(|q| [q[0].to_bits(), q[1].to_bits()]).collect();
                    let a_soi = |q: &P2| propres.contains(&[q[0].to_bits(), q[1].to_bits()]);
                    segments.retain(|s| !a_soi(&s[0]) && !a_soi(&s[1]));
                    g.accroche =
                        super::accroche::deplacement_accroche(&points, brut_m, &segments, tolerance, axe);
                    index.noter(debut.elapsed(), segments.len());
                }
            }
            edition.glisse = Some(g);
        }
        return;
    }
    *vue_glisse = None;
    *brut = (None, None);

    let Some((p, h)) = edition.curseur else {
        return;
    };
    // F : la caméra 3D va regarder le point sous le curseur (depuis le Plan ou la 3D) ; le Plan seul s'ouvre en
    // Plan + 3D pour qu'on y soit.
    if touches.just_pressed(KeyCode::KeyF) && !zone.clavier_ui {
        orbite.cible = Vec3::new(p[0] as f32, h as f32, p[1] as f32);
        orbite.elevation = 0.0;
        orbite.distance = orbite.distance.min(250.0);
        if edition.disposition == Disposition::Plan {
            edition.disposition = Disposition::Partagee;
        }
        projet.info(format!("Caméra 3D sur ({:.0} ; {:.0}).", p[0], p[1]));
    }
    let appui = boutons.just_pressed(MouseButton::Left);
    // Mesure S1 c : le temps du clic compte le rayon vers le bâti et `selectionner`.
    let debut = std::time::Instant::now();
    // Bâtiment visé au clic : en 3D, le rayon touche d'abord les murs et les toits, pas le sol derrière.
    let bat = if appui {
        batiment_sous_curseur(&mut projet.carte, p, h, vue, camera, curseur)
    } else {
        None
    };
    // Clic sur la mini-carte : elle s'agrandit (vue partagée).
    if appui && vue == Some(Vue::Plan) && edition.disposition == Disposition::Perspective {
        edition.disposition = Disposition::Partagee;
        return;
    }
    // Calques : seules les catégories visibles dans la vue du clic et sans cadenas se sélectionnent.
    let filtre = calques.filtre(vue);
    // Gizmo de la sélection (bâtiments, objets) : il passe avant tout autre clic. Pas sur une catégorie verrouillée ou
    // cachée dans cette vue (on ne déplace pas ce qu'on ne voit pas).
    if appui
        && super::gizmo::actif(&edition)
        && Categorie::de(&edition.selection).is_none_or(|c| filtre.ok(c))
        && let (Some((v, cam, gt)), Some(c)) = (camera, curseur)
        && let Some(saisie) =
            super::gizmo::poignee_sous(*v, cam, gt, c, &mut projet, &edition.selection.clone())
    {
        edition.glisse = Some(Glisse::nouveau(p, c, CibleGlisse::Gizmo(saisie)));
        return;
    }
    // Maj+clic : sélectionner depuis n'importe quel outil.
    let viseur = camera.zip(curseur).map(|((_, cam, gt), c)| (cam, gt, c));
    if appui && maj && edition.outil != Outil::Selection {
        selectionner(
            &mut projet,
            &mut edition,
            p,
            bat,
            viseur,
            false,
            filtre,
            nature.instantane(),
        );
        journal_selection("clic", debut, &projet, &edition);
        return;
    }
    match edition.outil {
        Outil::Selection => {
            if appui {
                selectionner(
                    &mut projet,
                    &mut edition,
                    p,
                    bat,
                    viseur,
                    ctrl,
                    filtre,
                    nature.instantane(),
                );
                journal_selection("clic", debut, &projet, &edition);
            }
        }
        Outil::Marqueur => {
            if appui {
                let nom = edition.nom_marqueur.clone();
                let icone = (edition.icone_marqueur.as_str(), edition.couleur_marqueur);
                let r = projet.carte.poser_marqueur(&nom, icone, p);
                if let Ok(id) = r {
                    edition.selection = Selection::Marqueur(id);
                }
                projet.resultat(r, |_| format!("Marqueur « {nom} » posé."));
            }
        }
        Outil::Cascade => {
            if appui {
                let marge = marge_ecran_m(&mut projet, p, viseur).max(2.0);
                match projet.carte.paysage.riviere_en(p, marge) {
                    Some(id) => {
                        let h = edition.hauteur_cascade;
                        let r = projet.carte.poser_cascade(id, p, h, marge);
                        edition.selection = Selection::Riviere(id);
                        projet.resultat(r, |d| {
                            format!("Cascade de {h:.1} m posée à {d:.0} m de la source.")
                        });
                    }
                    None => projet.echec("Cliquez sur une rivière pour y poser la cascade."),
                }
            }
        }
        Outil::Tracer
        | Outil::ZoneLibre
        | Outil::ZoneSol(_)
        | Outil::LigneElectrique
        | Outil::Riviere
        | Outil::Grotte => {
            if appui {
                // Double-clic (même point) : termine. Comparé au point brut, pas au point accroché (une accroche sur le
                // point précédent ne termine pas le tracé par surprise).
                let q = edition.aimant_vise.map_or(p, |(a, _)| a.point);
                if edition
                    .points
                    .last()
                    .is_some_and(|d| mcf_geo::distance(*d, p) < 0.75)
                {
                    terminer(&mut projet, &mut edition, alt);
                } else if edition.points.last() == Some(&q) {
                    projet
                        .echec("Point refusé : l'aimant le pose sur le point précédent (Alt : sans aimant).");
                } else {
                    edition.points.push(q);
                }
            }
        }
        Outil::Mesurer => {
            if appui {
                let q = edition.aimant_vise.map_or(p, |(a, _)| a.point);
                if edition.mesure_figee {
                    // Mesure figée : le clic en commence une autre.
                    edition.points.clear();
                    edition.mesure_figee = false;
                    edition.points.push(q);
                } else if edition.points.len() >= 2
                    && edition
                        .points
                        .last()
                        .is_some_and(|d| mcf_geo::distance(*d, p) < 0.75)
                {
                    edition.mesure_figee = true;
                } else if edition.points.last() != Some(&q) {
                    edition.points.push(q);
                }
            }
        }
        Outil::Pinceau(outil) => {
            if appui && ctrl {
                edition.cible = h;
                projet.info(format!("Altitude cible : {h:.1} m."));
                return;
            }
            if boutons.pressed(MouseButton::Left) && !ctrl {
                let dt = f64::from(temps.delta_secs()).min(0.05);
                let force = match outil {
                    Pinceau::Lever | Pinceau::Abaisser | Pinceau::Naturel => edition.force * dt,
                    Pinceau::Lisser | Pinceau::Aplanir => (edition.force * 0.25 * dt).clamp(0.0, 1.0),
                };
                let (rayon, cible) = (edition.rayon, edition.cible);
                projet.carte.pinceau(outil, p, rayon, force, cible);
            }
        }
        Outil::PeindreSol(surface) => {
            // Ctrl+clic : prendre le revêtement sous la souris (terrain nu : gomme).
            if appui && ctrl {
                let s = projet
                    .carte
                    .peinture
                    .surface(&projet.carte.manifeste, p)
                    .map(|s| s.0);
                edition.outil = Outil::PeindreSol(s);
                projet.info(format!(
                    "Revêtement pris : {}.",
                    s.map_or("terrain nu (gomme)", mcf_carte::peinture::Surface::nom)
                ));
                return;
            }
            if boutons.pressed(MouseButton::Left) && !ctrl {
                let dt = f64::from(temps.delta_secs()).min(0.05);
                let force = (edition.sol_debit * 8.0 * dt).min(1.0);
                let (rayon, durete) = (edition.sol_rayon, edition.sol_durete);
                if !projet.carte.peindre_sol(surface, p, rayon, durete, force) && appui {
                    projet.echec(format!(
                        "Plafond de peinture atteint ({} blocs de 64 m) : gommez ailleurs pour peindre ici.",
                        mcf_carte::peinture::MAX_BLOCS
                    ));
                }
            }
        }
        Outil::PeindreNature(_) => {
            // Le coup est appliqué par `nature::appliquer_coup` (palettes de l'onglet), dans la même image.
            if boutons.pressed(MouseButton::Left) && !ctrl {
                edition.coup_nature = Some(p);
            }
        }
        Outil::Affecter => {
            if appui {
                let (f, d) = (edition.famille, edition.densite);
                let r = projet.carte.affecter(p, f, d);
                projet.resultat(r, |_| {
                    format!(
                        "Îlot affecté : {} · {}. Outil « Lotir » pour faire pousser le bâti.",
                        f.nom(),
                        d.nom()
                    )
                });
            }
        }
        Outil::DeplacerReference => {
            if appui {
                match edition.reference_active {
                    Some(id) => {
                        edition.glisse = Some(Glisse::nouveau(
                            p,
                            curseur.unwrap_or_default(),
                            CibleGlisse::Reference(id),
                        ));
                    }
                    None => projet.echec("Choisissez d'abord un calque de référence (étape 1)."),
                }
            }
        }
        Outil::CalerReference => {
            if appui {
                if edition.points.len() >= 2 {
                    edition.points.clear();
                }
                edition.points.push(p);
                if edition.points.len() == 2 {
                    projet.info("Deux repères posés : saisissez leur distance réelle, puis « Caler ».");
                }
            }
        }
        Outil::Releve => {
            if appui {
                super::releve::analyser(&mut projet, &mut edition, p);
            }
        }
        Outil::PeindreCalque(mode) => {
            let Some(id) = edition.reference_active else {
                if appui {
                    projet.echec("Choisissez d'abord le calque de relief (étape 1).");
                }
                return;
            };
            // Ctrl+clic : prendre le gris sous le curseur comme gris visé par « Niveau ».
            if appui && ctrl {
                let carte = &projet.carte;
                if let (Some(r), Some(image)) = (
                    carte.references.references.get(&id),
                    carte.images_references.get(&id),
                ) {
                    let (px, py) = r.vers_image(p);
                    if let Some(g) = mcf_carte::relief_image::gris(image, px, py) {
                        edition.calque_gris = g;
                        projet.info(format!("Gris visé : {g:.2}."));
                    }
                }
                return;
            }
            if boutons.pressed(MouseButton::Left) && !ctrl {
                // Force par seconde, ramenée à l'image (bornée si l'image ralentit).
                let dt = f64::from(temps.delta_secs()).min(0.05);
                let force = (edition.calque_force * dt).clamp(0.0, 1.0);
                let (rayon, gris) = (edition.calque_rayon_m, edition.calque_gris);
                if let Err(e) = projet.carte.peindre_reference(id, mode, p, rayon, force, gris)
                    && appui
                {
                    // Une seule fois par geste (pas un message par image).
                    projet.echec(e);
                }
            }
        }
        Outil::Poser(i) => {
            if appui {
                match catalogue.fiches.get(i) {
                    Some(f) => {
                        let r = projet
                            .carte
                            .poser_modele(f, p, edition.cap_pose, super::fondations::DEFAUT);
                        let nom = f.nom.clone();
                        projet.resultat(r, |_| {
                            format!(
                                "« {nom} » posé. Cliquez pour en poser un autre, R : tourner, Échap : fini."
                            )
                        });
                    }
                    None => edition.outil = Outil::Selection,
                }
            }
        }
        Outil::PoserObjet(place) => {
            if appui {
                match biblio.biblio.as_ref().and_then(|b| b.objet(place)) {
                    Some(o) => {
                        let r = projet.carte.poser_objet(&o.id, p, edition.cap_pose);
                        let nom = o.nom.clone();
                        projet.resultat(r, |_| {
                            format!(
                                "« {nom} » posé. Cliquez pour en poser un autre, R : tourner, Échap : fini."
                            )
                        });
                    }
                    None => edition.outil = Outil::Selection,
                }
            }
        }
        // Le tracé, son aperçu et sa validation sont gérés ensemble par `pose_ligne`.
        Outil::PoserLigne(_) => {}
        Outil::Lotir => {
            if appui {
                // Un clic sur un bâtiment le sélectionne (pour le déplacer) au lieu de tout relotir.
                if bat.is_some() {
                    selectionner(
                        &mut projet,
                        &mut edition,
                        p,
                        bat,
                        viseur,
                        ctrl,
                        filtre,
                        nature.instantane(),
                    );
                    return;
                }
                match quartier_en(&mut projet.carte, p) {
                    Some(id) => {
                        let r = projet.carte.lotir(id);
                        projet.resultat(r, |n| {
                            format!(
                                "{n} bâtiment(s) ont poussé. Cliquez un bâtiment pour le sélectionner et le glisser."
                            )
                        });
                    }
                    None => projet.echec("Aucun quartier ici : affectez d'abord l'îlot (étape 4)."),
                }
            }
        }
    }
}

/// Mesure S1 c (`mcf/docs/calques-editeur.md`) : temps brut d'un geste de sélection, en ms, avec la taille de la
/// carte et le genre du résultat. Une ligne par geste (pas par image) : coût nul hors des clics.
fn journal_selection(geste: &str, debut: std::time::Instant, projet: &Projet, edition: &Edition) {
    let ms = debut.elapsed().as_secs_f64() * 1000.0;
    let resultat = match &edition.selection {
        Selection::Rien => "rien".to_owned(),
        Selection::Batiments(v) => format!("{} bâtiment(s)", v.len()),
        Selection::Objets(v) => format!("{} objet(s)", v.len()),
        autre => format!("{autre:?}"),
    };
    let carte = &projet.carte;
    info!(
        target: "mcf_editor::mesure_selection",
        "sélection {geste} : {ms:.3} ms → {resultat} (carte : {} bâtiments, {} objets, {} tronçons)",
        carte.batiments.len(),
        carte.decor.len(),
        carte.reseau.troncons.len(),
    );
}

/// Distance au sol (m) au-delà de laquelle un clic ne prend pas une plante : dans une forêt, un clic hors des troncs
/// garde le rectangle de sélection.
const MARGE_PLANTE_MAX_M: f64 = 3.0;

/// Clic de sélection. `viseur` (caméra, transformée, curseur) permet d'attraper les poignées du tronçon
/// sélectionné ; `ctrl` : ajoute / retire (bâtiments), insère / supprime un point (tronçon sélectionné). `filtre` :
/// catégories sélectionnables (calques) ; les poignées et les points suivent la catégorie de leur objet.
#[allow(clippy::too_many_arguments)]
fn selectionner(
    projet: &mut Projet,
    edition: &mut Edition,
    p: P2,
    bat: Option<Id>,
    viseur: Option<(&Camera, &GlobalTransform, Vec2)>,
    ctrl: bool,
    filtre: Filtre,
    nature: Option<&mcf_monde::rendu::nature::Instantane>,
) {
    // Curseur à l'écran au départ d'un glisser (seuil de mouvement, `Glisse::bouge`).
    let px = viseur.map_or(Vec2::ZERO, |(.., c)| c);
    // 0. Sommets et bords de la zone libre sélectionnée.
    if let Selection::Quartier(id) = edition.selection
        && filtre.ok(Categorie::Quartiers)
        && let Some(z) = projet.carte.quartiers.zones.get(&id)
        && let Some((cam, gt, c)) = viseur
    {
        let poly = z.polygone.clone();
        let terrain = &projet.carte.derive().terrain;
        let ecran = |q: P2| {
            let w = Vec3::new(q[0] as f32, terrain.hauteur(q) as f32, q[1] as f32);
            cam.world_to_viewport(gt, w).ok()
        };
        let sommet = poly
            .iter()
            .position(|q| ecran(*q).is_some_and(|s| s.distance(c) <= 10.0));
        let n = poly.len();
        match (sommet, ctrl) {
            (Some(index), false) => {
                edition.glisse = Some(Glisse::nouveau(
                    poly[index],
                    px,
                    CibleGlisse::SommetZone { zone: id, index },
                ));
                return;
            }
            (Some(index), true) => {
                let mut nouveau = poly;
                nouveau.remove(index);
                let r = projet.carte.remodeler_zone(id, nouveau);
                projet.resultat(r, |()| {
                    "Sommet retiré (relotir la zone pour refaire le bâti).".into()
                });
                return;
            }
            (None, true) => {
                // Ctrl+clic près d'un bord : ajoute un sommet.
                let bord = (0..n).find(|&k| {
                    let (a, b) = (ecran(poly[k]), ecran(poly[(k + 1) % n]));
                    a.zip(b).is_some_and(|(a, b)| {
                        let ab = b - a;
                        let t = ((c - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                        (a + ab * t).distance(c) <= 8.0
                    })
                });
                if let Some(k) = bord {
                    let mut nouveau = poly;
                    nouveau.insert(k + 1, p);
                    let r = projet.carte.remodeler_zone(id, nouveau);
                    projet.resultat(r, |()| {
                        "Sommet ajouté (glissez-le ; Ctrl+clic dessus pour le retirer).".into()
                    });
                    return;
                }
            }
            (None, false) => {}
        }
    }
    // 1. Poignées et tracé du tronçon sélectionné.
    if let Selection::Troncon(id) = edition.selection
        && filtre.ok(Categorie::Routes)
        && projet.carte.reseau.troncons.get(&id).is_some_and(|t| !t.verrou)
    {
        let controle = projet
            .carte
            .reseau
            .troncons
            .get(&id)
            .and_then(|t| projet.carte.reseau.controle(t))
            .map(|(pts, _)| pts)
            .unwrap_or_default();
        let terrain = &projet.carte.derive().terrain;
        let proche = viseur
            .and_then(|(cam, gt, c)| poignee_sous_curseur(&controle, terrain, cam, gt, c))
            .map(|i| (i, &controle[i]));
        match (proche, ctrl) {
            (Some((index, _)), true) => {
                supprimer_point(projet, id, index, controle.len());
                return;
            }
            (Some((index, q)), false) => {
                edition.glisse = Some(Glisse::nouveau(
                    *q,
                    px,
                    CibleGlisse::Poignee {
                        troncon: id,
                        index,
                        nombre: controle.len(),
                    },
                ));
                return;
            }
            (None, true) => {
                let profils = projet.carte.manifeste.profils;
                let marge = marge_ecran_m(projet, p, viseur);
                if projet.carte.derive().geo.troncon_proche(p, &profils, marge) == Some(id) {
                    inserer_point(projet, id, &controle, p);
                    return;
                }
            }
            (None, false) => {}
        }
    }
    // 1 bis. Points de la rivière ou de la grotte sélectionnée : poignées à glisser.
    let points_sel = match edition.selection {
        _ if !filtre.ok(Categorie::Rivieres) => None,
        Selection::Riviere(id) => projet
            .carte
            .paysage
            .rivieres
            .get(&id)
            .map(|r| (id, false, r.points.clone())),
        Selection::Grotte(id) => projet
            .carte
            .paysage
            .grottes
            .get(&id)
            .map(|g| (id, true, g.points.clone())),
        _ => None,
    };
    if let (Some((id, grotte, pts)), Some((cam, gt, c))) = (points_sel, viseur) {
        let terrain = &projet.carte.derive().terrain;
        let proche = pts.iter().position(|q| {
            let w = Vec3::new(q[0] as f32, terrain.hauteur(*q) as f32, q[1] as f32);
            cam.world_to_viewport(gt, w).is_ok_and(|s| s.distance(c) <= 10.0)
        });
        if let Some(index) = proche {
            edition.glisse = Some(Glisse::nouveau(
                pts[index],
                px,
                CibleGlisse::PointPaysage { id, grotte, index },
            ));
            return;
        }
    }
    // 1 ter. Marqueur (un piquet fin : il passe avant tout le reste). Se glisse aussitôt.
    let marge_marqueur = marge_ecran_m(projet, p, viseur).max(0.8) * 1.6;
    if let Some(id) = projet
        .carte
        .paysage
        .marqueur_en(p, marge_marqueur)
        .filter(|_| filtre.ok(Categorie::Marqueurs))
    {
        edition.selection = Selection::Marqueur(id);
        edition.glisse = Some(Glisse::nouveau(p, px, CibleGlisse::Marqueur(id)));
        suivre_selection(edition);
        return;
    }
    // 2. Objet de décor (petit : il passe avant le bâtiment ou la route sur lesquels il est posé). Ctrl : ajoute /
    // retire de la sélection.
    let marge_objet = marge_ecran_m(projet, p, viseur).max(0.8) * 1.5;
    if let Some(id) = objet_en(&projet.carte, p, marge_objet).filter(|_| filtre.ok(Categorie::Decor)) {
        let mut ids = match &edition.selection {
            Selection::Objets(v) => v.clone(),
            _ => Vec::new(),
        };
        if ctrl {
            if let Some(i) = ids.iter().position(|x| *x == id) {
                ids.remove(i);
            } else {
                ids.push(id);
            }
            edition.selection = if ids.is_empty() {
                Selection::Rien
            } else {
                Selection::Objets(ids)
            };
        } else {
            if !ids.contains(&id) {
                ids = vec![id];
            }
            edition.selection = Selection::Objets(ids);
            edition.glisse = Some(Glisse::nouveau(p, px, CibleGlisse::Objets));
        }
        suivre_selection(edition);
        return;
    }
    // 2 bis. Arbre ou buisson de la nature (E6, point 3) : clic au pied, sans Ctrl (une plante à la fois).
    if !ctrl
        && filtre.ok(Categorie::Decor)
        && let Some(nature) = nature
        && let Some(visee) =
            mcf_monde::rendu::nature::plante_proche(nature, p, marge_objet.min(MARGE_PLANTE_MAX_M))
    {
        projet.info(format!(
            "Plante sélectionnée : {} (gizmo pour la déplacer).",
            visee.plante.modele
        ));
        edition.selection = Selection::Plante(Box::new(visee));
        suivre_selection(edition);
        return;
    }
    // 3. Bâtiment (Ctrl : ajoute / retire de la sélection).
    if let Some(id) = bat
        .or_else(|| batiment_en(&projet.carte, p))
        .filter(|_| filtre.ok(Categorie::Bati))
    {
        let mut ids = match &edition.selection {
            Selection::Batiments(v) => v.clone(),
            _ => Vec::new(),
        };
        if ctrl {
            if let Some(i) = ids.iter().position(|x| *x == id) {
                ids.remove(i);
            } else {
                ids.push(id);
            }
            edition.selection = if ids.is_empty() {
                Selection::Rien
            } else {
                Selection::Batiments(ids)
            };
        } else {
            if !ids.contains(&id) {
                ids = vec![id];
            }
            edition.selection = Selection::Batiments(ids);
            edition.glisse = Some(Glisse::nouveau(p, px, CibleGlisse::Batiments));
        }
        suivre_selection(edition);
        return;
    }
    // Rien de petit sous le curseur : un glisser tire un rectangle de sélection, un clic simple (relâché sans
    // bouger, voir `fin_rectangle`) choisit la ligne, la route ou le quartier.
    if let Some((_, _, c)) = viseur {
        edition.glisse = Some(Glisse::nouveau(p, c, CibleGlisse::Rectangle { ajouter: ctrl }));
        return;
    }
    selectionner_au_sol(projet, edition, p, viseur, filtre);
}

/// Clic sur ce qui reste quand ni objet ni bâtiment n'est visé : 4. ligne électrique (un trait fin, cliqué à
/// quelques pixels près : avant la route qu'elle longe peut-être), 5. tronçon, 6. quartier.
fn selectionner_au_sol(
    projet: &mut Projet,
    edition: &mut Edition,
    p: P2,
    viseur: Option<(&Camera, &GlobalTransform, Vec2)>,
    filtre: Filtre,
) {
    let profils = projet.carte.manifeste.profils;
    let marge = marge_ecran_m(projet, p, viseur);
    let ok = |c| filtre.ok(c);
    let ligne = ok(Categorie::ReseauElectrique)
        .then(|| projet.carte.reseau.ligne_electrique_proche(p, marge))
        .flatten();
    let troncon = ok(Categorie::Routes)
        .then(|| projet.carte.derive().geo.troncon_proche(p, &profils, marge))
        .flatten();
    let riviere = ok(Categorie::Rivieres)
        .then(|| projet.carte.paysage.riviere_en(p, marge))
        .flatten();
    let grotte = ok(Categorie::Rivieres)
        .then(|| projet.carte.paysage.grotte_en(p, marge))
        .flatten();
    let quartiers = ok(Categorie::Quartiers);
    edition.selection = if let Some(id) = ligne {
        Selection::LigneElectrique(id)
    } else if let Some(id) = troncon {
        Selection::Troncon(id)
    } else if let Some(id) = riviere {
        Selection::Riviere(id)
    } else if let Some(id) = grotte {
        Selection::Grotte(id)
    } else if let Some(id) = quartiers.then(|| quartier_en(&mut projet.carte, p)).flatten() {
        Selection::Quartier(id)
    } else {
        Selection::Rien
    };
    suivre_selection(edition);
}

/// Candidats du rectangle (identifiant, point au sol) : bâtiments puis objets de décor, sans les catégories
/// verrouillées ou cachées dans la vue (un bâti verrouillé laisse passer le décor).
fn candidats_rectangle(carte: &Carte, filtre: Filtre) -> (Vec<(Id, P2)>, Vec<(Id, P2)>) {
    let bats = if filtre.ok(Categorie::Bati) {
        carte.batiments.iter().map(|(id, b)| (*id, b.centre())).collect()
    } else {
        Vec::new()
    };
    let objets = if filtre.ok(Categorie::Decor) {
        carte.decor.iter().map(|(id, o)| (*id, o.position)).collect()
    } else {
        Vec::new()
    };
    (bats, objets)
}

/// En deçà (pixels), un rectangle de sélection relâché est un simple clic.
const SEUIL_RECTANGLE_PX: f32 = 5.0;

/// Rectangle de sélection relâché : bâtiments dont le centre (au sol) tombe dedans à l'écran, sinon objets de décor.
/// Trop petit, c'est un clic au point de départ. `viseur` : caméra de la vue où le rectangle a été tiré.
fn fin_rectangle(
    projet: &mut Projet,
    edition: &mut Edition,
    g: Glisse,
    ajouter: bool,
    viseur: Option<(&Camera, &GlobalTransform)>,
    filtre: Filtre,
) {
    let [a, b] = g.ecran;
    let Some((cam, gt)) = viseur.filter(|_| a.distance(b) >= SEUIL_RECTANGLE_PX) else {
        selectionner_au_sol(projet, edition, g.depart, viseur.map(|(c, t)| (c, t, a)), filtre);
        return;
    };
    let (min, max) = (a.min(b), a.max(b));
    let carte = &mut projet.carte;
    let (bats, objets) = candidats_rectangle(carte, filtre);
    let terrain = &carte.derive().terrain;
    let dedans = |v: Vec<(Id, P2)>| -> Vec<Id> {
        v.into_iter()
            .filter(|(_, q)| {
                let w = Vec3::new(q[0] as f32, terrain.hauteur(*q) as f32, q[1] as f32);
                cam.world_to_viewport(gt, w)
                    .is_ok_and(|s| s.cmpge(min).all() && s.cmple(max).all())
            })
            .map(|(id, _)| id)
            .collect()
    };
    let (bats, objets) = (dedans(bats), dedans(objets));
    let fusion = |mut v: Vec<Id>, ajout: Vec<Id>| {
        for id in ajout {
            if !v.contains(&id) {
                v.push(id);
            }
        }
        v
    };
    let ancienne = std::mem::take(&mut edition.selection);
    edition.selection = match ancienne {
        // Les bâtiments passent avant le décor (un seul genre par sélection).
        Selection::Batiments(v) if ajouter && !bats.is_empty() => Selection::Batiments(fusion(v, bats)),
        _ if !bats.is_empty() => Selection::Batiments(bats),
        Selection::Objets(v) if ajouter && !objets.is_empty() => Selection::Objets(fusion(v, objets)),
        _ if !objets.is_empty() => Selection::Objets(objets),
        ancienne if ajouter => ancienne,
        _ => Selection::Rien,
    };
    match &edition.selection {
        Selection::Batiments(v) => projet.info(format!("{} bâtiment(s) sélectionné(s).", v.len())),
        Selection::Objets(v) => projet.info(format!("{} objet(s) de décor sélectionné(s).", v.len())),
        _ => projet.info("Aucun bâtiment ni objet dans le rectangle."),
    }
    suivre_selection(edition);
}

/// Portions de route plus raides que la pente maximale de leur classe (spec §4.4) : la pente n'est pas imposée, elle
/// est signalée en rouge (Plan et 3D) et se corrige en sculptant le relief. Polylignes recalculées seulement quand la
/// carte change.
pub fn dessiner_pentes(
    mut dessus_3d: Gizmos<GizmosDessus>,
    mut dessus_plan: Gizmos<GizmosPlanDessus>,
    mut projet: ResMut<Projet>,
    calques: Res<Calques>,
    mut cache: Local<Option<(mcf_carte::Revisions, Vec<Vec<Vec3>>)>>,
) {
    let revisions = projet.carte.revisions;
    if cache.as_ref().is_none_or(|(r, _)| *r != revisions) {
        // `bypass_change_detection` : lire les dérivés ne modifie pas le projet.
        let carte = &mut projet.bypass_change_detection().carte;
        let profils = carte.manifeste.profils;
        let verrouilles: std::collections::HashSet<_> = carte
            .reseau
            .troncons
            .iter()
            .filter(|(_, t)| t.verrou)
            .map(|(id, _)| *id)
            .collect();
        let d = carte.derive();
        let mut traits = Vec::new();
        for (id, g) in &d.geo.troncons {
            if verrouilles.contains(id) {
                continue;
            }
            let limite = profils.get(g.classe).pente_max;
            for seg in g.axe.windows(2) {
                let h0 = d.terrain.hauteur(seg[0]);
                let h1 = d.terrain.hauteur(seg[1]);
                if (h1 - h0).abs() / mcf_geo::distance(seg[0], seg[1]).max(1e-6) > limite {
                    traits.push(vec![
                        Vec3::new(seg[0][0] as f32, h0 as f32 + 0.15, seg[0][1] as f32),
                        Vec3::new(seg[1][0] as f32, h1 as f32 + 0.15, seg[1][1] as f32),
                    ]);
                }
            }
        }
        *cache = Some((revisions, traits));
    }
    let Some((_, traits)) = cache.as_ref() else {
        return;
    };
    // Calques : les pentes sont des repères des routes (œil des routes de chaque vue).
    let vu_plan = calques.visible(Categorie::Routes, Vue::Plan);
    let vu_3d = calques.visible(Categorie::Routes, Vue::Perspective);
    let y_plan = (projet.carte.manifeste.altitude_max_m + REPERES_PLAN_M - 1.0) as f32;
    let rouge = Color::srgb(0.95, 0.12, 0.1);
    for t in traits {
        if vu_plan {
            dessus_plan.linestrip(t.iter().map(|p| p.with_y(y_plan)), rouge);
        }
        if vu_3d {
            dessus_3d.linestrip(t.iter().copied(), rouge);
        }
    }
}

/// Rectangle de sélection en cours, par-dessus les vues (coordonnées logiques de la fenêtre, celles d'egui).
pub fn dessiner_rectangle(mut contexts: bevy_egui::EguiContexts, edition: Res<Edition>) -> Result {
    let Some(Glisse {
        ecran: [a, b],
        cible: CibleGlisse::Rectangle { .. },
        ..
    }) = edition.glisse
    else {
        return Ok(());
    };
    if a.distance(b) < SEUIL_RECTANGLE_PX {
        return Ok(());
    }
    use bevy_egui::egui;
    let ctx = contexts.ctx_mut()?;
    let r = egui::Rect::from_two_pos(egui::pos2(a.x, a.y), egui::pos2(b.x, b.y));
    let peintre = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("rectangle_selection"),
    ));
    peintre.rect_filled(r, 0.0, egui::Color32::from_rgba_unmultiplied(255, 200, 30, 28));
    peintre.rect_stroke(
        r,
        0.0,
        egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 210, 40)),
        egui::StrokeKind::Inside,
    );
    Ok(())
}

/// Rayon minimal (px) où le clic prend un point de route, quel que soit le zoom : plus large que le cercle dessiné
/// quand celui-ci est petit à l'écran (vue éloignée).
const PRISE_POIGNEE_PX: f32 = 14.0;
/// Rayon (m) du cercle dessiné autour d'un point de route, et sa hauteur au-dessus du terrain (m).
const RAYON_POIGNEE_M: f32 = 2.0;
const DESSUS_POIGNEE_M: f64 = 0.6;

/// Point du tracé `controle` sous le curseur `c` (pixels de la fenêtre) : le plus proche du curseur à l'écran parmi
/// ceux dont le cercle dessiné, ou au moins un disque de [`PRISE_POIGNEE_PX`], contient le curseur. Deux points
/// voisins se départagent ainsi par la distance, pas par leur ordre dans le tracé.
fn poignee_sous_curseur(
    controle: &[P2],
    terrain: &mcf_carte::relief::Relief,
    cam: &Camera,
    gt: &GlobalTransform,
    c: Vec2,
) -> Option<usize> {
    plus_proche_dans_rayon(controle.iter().enumerate().filter_map(|(i, q)| {
        let w = Vec3::new(
            q[0] as f32,
            (terrain.hauteur(*q) + DESSUS_POIGNEE_M) as f32,
            q[1] as f32,
        );
        let s = cam.world_to_viewport(gt, w).ok()?;
        let cercle = cam
            .world_to_viewport(gt, w + Vec3::X * RAYON_POIGNEE_M)
            .map_or(0.0, |b| b.distance(s));
        Some((i, s.distance(c), cercle.max(PRISE_POIGNEE_PX)))
    }))
}

/// Parmi des candidats `(indice, distance au curseur, rayon de prise)` (px) : l'indice le plus proche dans son rayon.
fn plus_proche_dans_rayon(candidats: impl Iterator<Item = (usize, f32, f32)>) -> Option<usize> {
    candidats
        .filter(|(_, d, rayon)| d <= rayon)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, ..)| i)
}

/// Distance (m) qui fait `TOLERANCE_PX` pixels à l'écran autour de `p` : une route se clique à quelques pixels
/// près, quel que soit le zoom du Plan ou la distance de la caméra 3D.
fn marge_ecran_m(projet: &mut Projet, p: P2, viseur: Option<(&Camera, &GlobalTransform, Vec2)>) -> f64 {
    marge_px_m(projet, p, viseur, 8.0)
}

/// Geste qui prend l'aimant géométrique (S2 a) : outils de tracé (sauf les routes, qui ont leur accroche) et glisser
/// d'un sommet de zone ou d'un point de rivière ou de grotte.
fn aimante(edition: &Edition) -> bool {
    match edition.glisse {
        Some(g) => matches!(
            g.cible,
            CibleGlisse::SommetZone { .. } | CibleGlisse::PointPaysage { .. }
        ),
        None => matches!(
            edition.outil,
            Outil::ZoneLibre
                | Outil::ZoneSol(_)
                | Outil::LigneElectrique
                | Outil::Riviere
                | Outil::Grotte
                | Outil::Mesurer
        ),
    }
}

/// Au-delà, une sélection trop grande ne prend pas l'aimant géométrique (coût par image borné).
const MAX_POINTS_ACCROCHE: usize = 2000;

/// Axe d'un geste de déplacement qui prend l'aimant géométrique (S2 b) : bâtiments ou objets glissés, flèches X et Z
/// et carré libre du gizmo. `None` pour les autres gestes (hauteur, rotations, points, rectangle).
fn axe_accroche(g: &Glisse) -> Option<super::accroche::Axe> {
    use super::{accroche::Axe, gizmo::Poignee};
    match g.cible {
        CibleGlisse::Batiments | CibleGlisse::Objets => Some(Axe::Libre),
        CibleGlisse::Gizmo(s) => match s.poignee {
            Poignee::Libre => Some(Axe::Libre),
            Poignee::AxeX => Some(Axe::X),
            Poignee::AxeZ => Some(Axe::Z),
            _ => None,
        },
        _ => None,
    }
}

/// Points qui suivent un déplacement de la sélection : sommets des empreintes (bâtiments non verrouillés), positions
/// des objets de décor non verrouillés. Ordre fixe (sélection, puis sommets).
fn points_deplaces(carte: &Carte, selection: &Selection) -> Vec<P2> {
    match selection {
        Selection::Batiments(ids) => ids
            .iter()
            .filter_map(|id| carte.batiments.get(id))
            .filter(|b| !b.verrou)
            .flat_map(|b| b.empreinte.iter().copied())
            .collect(),
        Selection::Objets(ids) => ids
            .iter()
            .filter_map(|id| carte.decor.get(id))
            .filter(|o| !o.verrou)
            .map(|o| o.position)
            .collect(),
        Selection::Plante(visee) => {
            let [x, z] = visee.plante.position_m();
            vec![[f64::from(x), f64::from(z)]]
        }
        _ => Vec::new(),
    }
}

/// `px` pixels à l'écran, en mètres au sol au point `p` (0 sans caméra).
fn marge_px_m(projet: &mut Projet, p: P2, viseur: Option<(&Camera, &GlobalTransform, Vec2)>, px: f32) -> f64 {
    let Some((cam, gt, _)) = viseur else {
        return 0.0;
    };
    let h = projet.carte.derive().terrain.hauteur(p) as f32;
    let a = Vec3::new(p[0] as f32, h, p[1] as f32);
    match (
        cam.world_to_viewport(gt, a),
        cam.world_to_viewport(gt, a + Vec3::X),
    ) {
        (Ok(sa), Ok(sb)) if sa.distance(sb) > 1e-4 => f64::from(px / sa.distance(sb)).min(500.0),
        _ => 0.0,
    }
}

/// L'éditeur suit la sélection : une route ouvre l'étape Réseau, un bâtiment l'étape Bâti, un quartier l'étape
/// Quartiers (sauf depuis Bâti, qui lotit les quartiers), une rivière ou une grotte l'étape Eau. L'outil devient « sélection », le geste en cours est gardé.
fn suivre_selection(edition: &mut Edition) {
    let cible = match (&edition.selection, edition.etape) {
        (Selection::Troncon(_) | Selection::LigneElectrique(_), _) => Etape::Reseau,
        (Selection::Batiments(_), _) => Etape::Bati,
        (Selection::Quartier(_), Etape::Bati) => Etape::Bati,
        (Selection::Quartier(_), _) => Etape::Quartiers,
        (Selection::Grotte(_), Etape::Reseau) => Etape::Reseau,
        (Selection::Riviere(_) | Selection::Grotte(_), _) => Etape::Eau,
        (Selection::Objets(_) | Selection::Plante(_) | Selection::Marqueur(_) | Selection::Rien, e) => e,
    };
    if cible != edition.etape || edition.outil != Outil::Selection {
        edition.etape = cible;
        edition.outil = Outil::Selection;
        edition.points.clear();
    }
}

/// Insère un point de forme sur le segment du tracé le plus proche de `p`.
fn inserer_point(projet: &mut Projet, id: Id, controle: &[P2], p: P2) {
    let Some(k) = (0..controle.len().saturating_sub(1)).min_by(|a, b| {
        let da = mcf_geo::distance_segment(p, controle[*a], controle[*a + 1]);
        let db = mcf_geo::distance_segment(p, controle[*b], controle[*b + 1]);
        da.total_cmp(&db)
    }) else {
        return;
    };
    let r = projet.carte.modifier("Ajouter un point", |tx| {
        let t = tx
            .reseau()
            .troncons
            .get_mut(&id)
            .ok_or_else(|| "tronçon introuvable".to_string())?;
        if t.verrou {
            return Err("Route verrouillée".into());
        }
        let rayon = mcf_carte::reseau::rayon_defaut(t.classe);
        t.points.insert(k, p);
        t.rayons.insert(k.min(t.rayons.len()), rayon);
        Ok(())
    });
    projet.resultat(r, |()| {
        "Point ajouté (glissez-le ; Ctrl+clic dessus pour le retirer).".into()
    });
}

/// Supprime un point de forme (les extrémités sont des carrefours : on ne les supprime pas ici).
fn supprimer_point(projet: &mut Projet, id: Id, index: usize, nombre: usize) {
    if index == 0 || index + 1 >= nombre {
        projet.echec("Une extrémité ne se supprime pas : supprimez le tronçon (Suppr) ou déplacez-la.");
        return;
    }
    let r = projet.carte.modifier("Retirer un point", |tx| {
        let t = tx
            .reseau()
            .troncons
            .get_mut(&id)
            .ok_or_else(|| "tronçon introuvable".to_string())?;
        if t.verrou {
            return Err("Route verrouillée".into());
        }
        if index - 1 < t.points.len() {
            t.points.remove(index - 1);
            t.rayons.remove(index - 1);
        }
        Ok(())
    });
    projet.resultat(r, |()| "Point retiré.".into());
}

/// Fait avancer un glisser d'une image : `curseur` à l'écran (pixels) et `point` visé au sol (m), s'ils sont
/// connus ; `brut` garde leurs valeurs de l'image précédente.
///
/// Le point et le curseur du geste avancent de l'écart depuis l'image précédente : sans Maj, ils suivent exactement
/// le curseur ; Maj tenu (`fin`, mouvement fin), [`FACTEUR_FIN`] fois cet écart. Appuyer ou lâcher Maj en plein
/// geste ne fait donc pas sauter l'objet. Le rectangle de sélection suit toujours le curseur.
fn suivre_curseur(
    g: &mut Glisse,
    brut: &mut (Option<Vec2>, Option<P2>),
    curseur: Option<Vec2>,
    point: Option<P2>,
    fin: bool,
) {
    let rectangle = matches!(g.cible, CibleGlisse::Rectangle { .. });
    let k = if fin && !rectangle { FACTEUR_FIN } else { 1.0 };
    if let Some(c) = curseur {
        let avant = brut.0.unwrap_or(g.ecran[1]);
        g.ecran[1] = if rectangle {
            c
        } else {
            g.ecran[1] + (c - avant) * k as f32
        };
        g.bouge |= c.distance(g.ecran[0]) >= SEUIL_GLISSER_PX;
        brut.0 = Some(c);
    }
    if let Some(p) = point {
        let avant = brut.1.unwrap_or(g.actuel);
        g.actuel = [
            g.actuel[0] + (p[0] - avant[0]) * k,
            g.actuel[1] + (p[1] - avant[1]) * k,
        ];
        brut.1 = Some(p);
    }
}

/// Fin d'un geste du gizmo sur une plante : position et rotation écrites dans les retouches de la végétation (une
/// étape d'historique). Une plante tirée devient une plante retirée plus une plante posée, qui reste sélectionnée.
fn deplacer_plante(projet: &mut Projet, edition: &mut Edition, g: Glisse, alt: bool) {
    let Selection::Plante(visee) = &edition.selection else {
        return;
    };
    let Some(t) = super::gizmo::transformation(&g, &edition.aimant, alt).filter(|t| !t.est_nulle()) else {
        return;
    };
    let avant = visee.plante.position_m();
    let (p, rotation) = super::gizmo::plante_transformee(&visee.plante, &t);
    let mut v = projet.carte.vegetation.clone();
    let id = match v.retouches.deplacer(&visee.cible, &visee.plante, p, rotation) {
        Ok(id) => id,
        Err(e) => {
            projet.echec(format!("Plante non déplacée : {e}."));
            return;
        }
    };
    let Some(plante) = v.retouches.posee(id).cloned() else {
        return;
    };
    let r = projet.carte.remplacer_vegetation(v);
    if r.is_ok() {
        let point = |q: [f32; 2]| [f64::from(q[0]), f64::from(q[1])];
        edition.nature_deplacements.push((point(avant), point(p)));
        edition.selection = Selection::Plante(Box::new(mcf_monde::rendu::nature::PlanteVisee {
            cible: mcf_vegetation::CiblePlante::Posee(id),
            plante,
        }));
    }
    projet.resultat(r, |()| "Plante déplacée.".to_string());
}

fn appliquer_glisse(projet: &mut Projet, edition: &Edition, g: Glisse, alt: bool) {
    let delta = [g.actuel[0] - g.depart[0], g.actuel[1] - g.depart[1]];
    // Un appui sans mouvement (le curseur n'a jamais quitté le rayon de `SEUIL_GLISSER_PX`) est un clic : rien ne
    // bouge. Au-delà, le déplacement compte tel quel, au millimètre près. (L'ancien seuil de 5 cm au sol renvoyait
    // l'objet à sa place après tout petit déplacement.) Les gestes du gizmo qui ne suivent pas le sol (hauteur,
    // inclinaison) ne déplacent pas `actuel`.
    if !g.bouge || (delta == [0.0, 0.0] && !matches!(g.cible, CibleGlisse::Gizmo(_))) {
        return;
    }
    match g.cible {
        // Traité au relâchement par `fin_rectangle` (il lui faut la caméra).
        CibleGlisse::Rectangle { .. } => {}
        CibleGlisse::Gizmo(_) if matches!(edition.selection, Selection::Objets(_)) => {
            let (Selection::Objets(ids), Some(t)) = (
                &edition.selection,
                super::gizmo::transformation(&g, &edition.aimant, alt),
            ) else {
                return;
            };
            if t.est_nulle() {
                return;
            }
            let r = projet.carte.transformer_objets(ids, &t);
            projet.resultat(r, |n| format!("{n} objet(s) transformé(s)."));
        }
        CibleGlisse::Batiments | CibleGlisse::Gizmo(_) => {
            let (Selection::Batiments(ids), Some(t)) = (
                &edition.selection,
                super::gizmo::transformation(&g, &edition.aimant, alt),
            ) else {
                return;
            };
            if t.est_nulle() {
                return;
            }
            let r = projet.carte.transformer_batiments(ids, &t);
            projet.resultat(r, |n| {
                let quoi = if t.cap_deg != 0.0 {
                    format!("tourné(s) de {:.1}°", t.cap_deg)
                } else if t.tangage_deg != 0.0 || t.roulis_deg != 0.0 {
                    format!("incliné(s) de {:.1}°", t.tangage_deg + t.roulis_deg)
                } else if t.dy_m != 0.0 {
                    format!("monté(s) de {:+.2} m", t.dy_m)
                } else {
                    "déplacé(s)".to_string()
                };
                format!("{n} bâtiment(s) {quoi} (désormais « manuels »).")
            });
        }
        CibleGlisse::Marqueur(id) => {
            let r = projet.carte.modifier("Déplacer un marqueur", |tx| {
                let m = tx
                    .paysage()
                    .marqueurs
                    .get_mut(&id)
                    .ok_or("marqueur introuvable")?;
                m.position = [m.position[0] + delta[0], m.position[1] + delta[1]];
                Ok(())
            });
            projet.resultat(r, |()| "Marqueur déplacé.".into());
        }
        CibleGlisse::PointPaysage { id, grotte, index } => {
            let q = g.actuel;
            let r = projet.carte.modifier("Déplacer un point", |tx| {
                let pts = if grotte {
                    tx.paysage().grottes.get_mut(&id).map(|x| &mut x.points)
                } else {
                    tx.paysage().rivieres.get_mut(&id).map(|x| &mut x.points)
                };
                let pt = pts.and_then(|v| v.get_mut(index)).ok_or("point introuvable")?;
                *pt = q;
                Ok(())
            });
            projet.resultat(r, |()| "Point déplacé.".into());
        }
        CibleGlisse::Objets => {
            let Selection::Objets(ids) = &edition.selection else {
                return;
            };
            let delta = super::gizmo::deplacement_glisse(&g, &edition.aimant, alt);
            if delta == [0.0, 0.0] {
                return;
            }
            let r = projet
                .carte
                .transformer_objets(ids, &mcf_carte::Transformation::deplacement(delta));
            projet.resultat(r, |n| format!("{n} objet(s) déplacé(s)."));
        }
        CibleGlisse::Reference(id) => {
            let r = projet
                .carte
                .modifier_reference(id, "Déplacer un calque de référence", |r| {
                    r.coin = [r.coin[0] + delta[0], r.coin[1] + delta[1]];
                    Ok(())
                });
            projet.resultat(r, |()| "Calque déplacé.".into());
        }
        CibleGlisse::SommetZone { zone, index } => {
            let Some(mut poly) = projet
                .carte
                .quartiers
                .zones
                .get(&zone)
                .map(|z| z.polygone.clone())
            else {
                return;
            };
            if let Some(q) = poly.get_mut(index) {
                *q = g.actuel;
            }
            let r = projet.carte.remodeler_zone(zone, poly);
            projet.resultat(r, |()| {
                "Zone modifiée (relotir la zone pour refaire le bâti).".into()
            });
        }
        CibleGlisse::Poignee {
            troncon,
            index,
            nombre,
        } => {
            let p = g.actuel;
            // Même règle que le tracé : une extrémité lâchée près d'un nœud ou d'une route s'y raccorde (sauf Alt ou
            // accroche coupée), et chaque croisement devient un carrefour.
            let accroche = if edition.accroche && !alt {
                mcf_carte::carte_de_test::ACCROCHE_M
            } else {
                0.0
            };
            let r = projet.carte.modifier("Éditer le tracé", |tx| {
                let (de, vers) = match tx.carte().reseau.troncons.get(&troncon) {
                    Some(t) => (t.de, t.vers),
                    None => return Err("tronçon introuvable".to_string()),
                };
                let (reseau, manifeste) = tx.reseau_et_manifeste();
                let noeud = if index == 0 {
                    Some(de)
                } else if index + 1 == nombre {
                    Some(vers)
                } else {
                    None
                };
                let ok = match noeud {
                    Some(n) => reseau.deplacer_noeud(n, p, manifeste),
                    None => reseau.deplacer_point(troncon, index - 1, p, manifeste),
                };
                if !ok {
                    return Err("point refusé (hors de la carte ?)".into());
                }
                let (a_verifier, fusion) = match noeud {
                    Some(n) => {
                        let m = reseau.raccorder_noeud(n, accroche);
                        (reseau.incidents(m), m != n)
                    }
                    None => (vec![troncon], false),
                };
                let mut carrefours = 0;
                for t in a_verifier {
                    if reseau.troncons.contains_key(&t) {
                        carrefours += reseau.couper_croisements(t, manifeste)?.len().saturating_sub(1);
                    }
                }
                Ok((fusion, carrefours))
            });
            projet.resultat(r, |(fusion, carrefours)| {
                let mut m = String::from("Tracé modifié");
                if fusion {
                    m.push_str(", raccordé au réseau");
                }
                if carrefours > 0 {
                    m.push_str(&format!(", {carrefours} carrefour(s) créé(s)"));
                }
                m + "."
            });
        }
    }
}

fn clavier(
    touches: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
    mut frappes: MessageReader<bevy::input::keyboard::KeyboardInput>,
) {
    // En conduite, le clavier est au véhicule (1 à 3 clignotants, R remettre sur les roues…), pas aux outils.
    if zone.clavier_ui || edition.conduite || (edition.promenade && edition.navigation) {
        return;
    }
    let ctrl = touches.pressed(KeyCode::ControlLeft) || touches.pressed(KeyCode::ControlRight);
    let maj = touches.pressed(KeyCode::ShiftLeft) || touches.pressed(KeyCode::ShiftRight);
    let alt = touches.pressed(KeyCode::AltLeft) || touches.pressed(KeyCode::AltRight);
    if ctrl {
        if touches.just_pressed(KeyCode::KeyZ) && !maj || touches.just_pressed(KeyCode::KeyW) && !maj {
            // Ctrl+Z (AZERTY : la touche physique W porte le Z).
            annuler(&mut projet, &mut edition);
        } else if touches.just_pressed(KeyCode::KeyY) || (touches.just_pressed(KeyCode::KeyZ) && maj) {
            refaire(&mut projet, &mut edition);
        } else if touches.just_pressed(KeyCode::KeyS) {
            enregistrer(&mut projet, &edition);
        } else if touches.just_pressed(KeyCode::KeyC) {
            super::copier::copier(&mut projet, &mut edition);
        } else if touches.just_pressed(KeyCode::KeyX) {
            super::copier::couper(&mut projet, &mut edition);
        } else if touches.just_pressed(KeyCode::KeyV) {
            super::copier::coller(&mut projet, &mut edition);
        } else if touches.just_pressed(KeyCode::KeyD) {
            super::copier::dupliquer(&mut projet, &mut edition);
        }
        return;
    }
    // H : aide des raccourcis.
    if touches.just_pressed(KeyCode::KeyH) {
        edition.aide_raccourcis = !edition.aide_raccourcis;
    }
    // G : afficher / masquer le gizmo de transformation.
    if touches.just_pressed(KeyCode::KeyG) {
        edition.gizmo_visible = !edition.gizmo_visible;
        let etat = if edition.gizmo_visible {
            "affiché"
        } else {
            "masqué (G pour le réafficher)"
        };
        projet.info(format!("Gizmo {etat}."));
    }
    if touches.just_pressed(KeyCode::KeyR) {
        let sens = if maj { -90.0 } else { 90.0 };
        tourner_90(&mut projet, &mut edition, sens);
    }
    // S3 c : longueur tapée pendant un tracé (chiffres, virgule ; Entrée pose, Retour arrière corrige, Échap efface).
    let saisie = super::mesure::saisie_ouverte(&edition);
    if saisie {
        for e in frappes.read() {
            if e.state == bevy::input::ButtonState::Pressed
                && let Some(texte) = &e.text
            {
                for c in texte.chars() {
                    super::mesure::taper(&mut edition.saisie_longueur, c);
                }
            }
        }
    } else {
        frappes.clear();
        if !edition.saisie_longueur.is_empty() {
            edition.saisie_longueur.clear();
        }
    }
    let tape = saisie && !edition.saisie_longueur.is_empty();
    if tape && touches.just_pressed(KeyCode::Escape) {
        edition.saisie_longueur.clear();
        return;
    }
    if tape && (touches.just_pressed(KeyCode::Enter) || touches.just_pressed(KeyCode::NumpadEnter)) {
        poser_saisie(&mut projet, &mut edition);
        return;
    }
    if tape && touches.just_pressed(KeyCode::Backspace) {
        edition.saisie_longueur.pop();
        return;
    }
    if touches.just_pressed(KeyCode::Escape)
        && matches!(edition.outil, Outil::Poser(_) | Outil::PoserObjet(_))
    {
        edition.outil = Outil::Selection;
        return;
    }
    if touches.just_pressed(KeyCode::Escape) {
        if edition.points.is_empty() {
            edition.selection = Selection::Rien;
        }
        edition.points.clear();
        edition.mesure_figee = false;
        edition.glisse = None;
    }
    if touches.just_pressed(KeyCode::Enter) || touches.just_pressed(KeyCode::NumpadEnter) {
        terminer(&mut projet, &mut edition, alt);
    }
    if touches.just_pressed(KeyCode::Backspace) {
        edition.points.pop();
    }
    if touches.just_pressed(KeyCode::Delete) {
        supprimer(&mut projet, &mut edition);
    }
    // ² (AZERTY ; ` en QWERTY), la touche au-dessus de Tab : outil de sélection de l'étape.
    if touches.just_pressed(KeyCode::Backquote) {
        if edition.outil_selection() {
            projet.info("Outil de sélection.");
        } else {
            projet.info("Pas d'outil de sélection dans cette étape.");
        }
    }
    // Pendant un tracé, les chiffres vont à la saisie de la longueur, pas au changement d'étape.
    if saisie {
        return;
    }
    for (k, e) in [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ]
    .into_iter()
    .zip(Etape::TOUTES)
    {
        if touches.just_pressed(k) {
            edition.aller_a(e);
        }
    }
}

/// S3 c : pose le point suivant du tracé à la longueur tapée, dans la direction du curseur.
fn poser_saisie(projet: &mut Projet, edition: &mut Edition) {
    let s = std::mem::take(&mut edition.saisie_longueur);
    let l = match super::mesure::lire_longueur(&s) {
        Ok(l) => l,
        Err(e) => {
            projet.echec(e);
            return;
        }
    };
    let Some(&dernier) = edition.points.last() else {
        return;
    };
    let Some((vise, _)) = edition.curseur else {
        projet.echec("Longueur tapée : placez le curseur sur la carte pour donner la direction.");
        return;
    };
    let Some(q) = super::mesure::point_a_distance(dernier, vise, l) else {
        projet.echec("Longueur tapée : éloignez le curseur du dernier point pour donner la direction.");
        return;
    };
    if !projet.carte.manifeste.contient(q) {
        projet.echec("Point refusé : hors des limites de la carte.");
        return;
    }
    edition.points.push(q);
    projet.info(format!("Point posé à {}.", super::mesure::format_longueur(l)));
}

/// R : tourne de `deg` le bâtiment en cours de pose, sinon les bâtiments sélectionnés (autour de leur centre).
pub fn tourner_90(projet: &mut Projet, edition: &mut Edition, deg: f64) {
    // R règle le côté de la rangée dans `pose_ligne`, sans tourner la sélection précédente.
    if matches!(edition.outil, Outil::PoserLigne(_)) {
        return;
    }
    if matches!(edition.outil, Outil::Poser(_) | Outil::PoserObjet(_)) {
        edition.cap_pose = mcf_carte::batiments::normaliser_cap(edition.cap_pose + deg);
        projet.info(format!("Cap de pose : {:.0}°.", edition.cap_pose));
        return;
    }
    if let Selection::Objets(ids) = &edition.selection {
        // Chaque objet tourne sur lui-même (un banc garde sa place, il change d'orientation).
        let r = projet.carte.modifier("Tourner des objets", |tx| {
            let mut n = 0;
            for id in ids {
                if let Some(o) = tx.objet(*id)
                    && !o.verrou
                {
                    let pivot = o.position;
                    o.transformer(&mcf_carte::Transformation::rotation(deg, pivot));
                    n += 1;
                }
            }
            Ok(n)
        });
        projet.resultat(r, |n| format!("{n} objet(s) tourné(s) de {deg:.0}°."));
        return;
    }
    let Selection::Batiments(ids) = &edition.selection else {
        return;
    };
    let Some(pivot) = super::gizmo::pivot(projet, ids) else {
        return;
    };
    let r = projet
        .carte
        .transformer_batiments(ids, &mcf_carte::Transformation::rotation(deg, pivot));
    projet.resultat(r, |n| format!("{n} bâtiment(s) tourné(s) de {deg:.0}°."));
}

/// Annule (et oublie une sélection qui ne correspondrait plus à rien).
pub fn annuler(projet: &mut Projet, edition: &mut Edition) {
    edition.enseigne_saisie = None;
    edition.points.clear();
    match projet.carte.annuler() {
        Some(l) => projet.info(format!("Annulé : {l}.")),
        None => projet.info("Rien à annuler."),
    }
    nettoyer_selection(projet, edition);
}

/// Refait.
pub fn refaire(projet: &mut Projet, edition: &mut Edition) {
    edition.enseigne_saisie = None;
    match projet.carte.refaire() {
        Some(l) => projet.info(format!("Refait : {l}.")),
        None => projet.info("Rien à refaire."),
    }
    nettoyer_selection(projet, edition);
}

pub(super) fn nettoyer_selection(projet: &Projet, edition: &mut Edition) {
    let c = &projet.carte;
    edition.selection = match std::mem::take(&mut edition.selection) {
        Selection::Batiments(v) => {
            let v: Vec<Id> = v.into_iter().filter(|i| c.batiments.contains_key(i)).collect();
            if v.is_empty() {
                Selection::Rien
            } else {
                Selection::Batiments(v)
            }
        }
        Selection::Objets(v) => {
            let v: Vec<Id> = v.into_iter().filter(|i| c.decor.contains_key(i)).collect();
            if v.is_empty() {
                Selection::Rien
            } else {
                Selection::Objets(v)
            }
        }
        Selection::Troncon(i) if c.reseau.troncons.contains_key(&i) => Selection::Troncon(i),
        Selection::Marqueur(i) if c.paysage.marqueurs.contains_key(&i) => Selection::Marqueur(i),
        Selection::Riviere(i) if c.paysage.rivieres.contains_key(&i) => Selection::Riviere(i),
        Selection::Grotte(i) if c.paysage.grottes.contains_key(&i) => Selection::Grotte(i),
        Selection::LigneElectrique(i) if c.reseau.lignes_electriques.contains_key(&i) => {
            Selection::LigneElectrique(i)
        }
        Selection::Quartier(i)
            if c.quartiers.affectations.contains_key(&i) || c.quartiers.zones.contains_key(&i) =>
        {
            Selection::Quartier(i)
        }
        Selection::Plante(visee) if plante_existe(&c.vegetation.retouches, &visee.cible) => {
            Selection::Plante(visee)
        }
        _ => Selection::Rien,
    };
}

/// La plante désignée existe-t-elle encore (annulation, suppression) ? Une plante tirée existe tant qu'elle n'est
/// pas retirée.
fn plante_existe(retouches: &mcf_vegetation::Retouches, cible: &mcf_vegetation::CiblePlante) -> bool {
    match cible {
        mcf_vegetation::CiblePlante::Posee(id) => retouches.posee(*id).is_some(),
        mcf_vegetation::CiblePlante::Tiree(cle) => !retouches.retirees.contains(cle),
    }
}

/// Couleur des repères de la peinture du sol : celle du revêtement dans le Plan, rouge pour la gomme.
fn couleur_sol(s: Option<mcf_carte::peinture::Surface>) -> Color {
    match s {
        Some(s) => {
            let [r, g, b] = s.couleur_plan();
            Color::srgb_u8(r, g, b)
        }
        None => Color::srgb(1.0, 0.3, 0.25),
    }
}

/// Polyligne posée sur le terrain final (un point tous les 2 m au plus).
fn drape(terrain: &mcf_carte::relief::Relief, pts: &[P2], ferme: bool, dessus: f64) -> Vec<Vec3> {
    let mut v = Vec::new();
    let n = pts.len();
    if n < 2 {
        return v;
    }
    let fin = if ferme { n } else { n - 1 };
    for k in 0..fin {
        let (a, b) = (pts[k], pts[(k + 1) % n]);
        let pas = (mcf_geo::distance(a, b) / 2.0).ceil().clamp(1.0, 500.0) as usize;
        for i in 0..pas {
            let t = i as f64 / pas as f64;
            let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            v.push(Vec3::new(
                q[0] as f32,
                (terrain.hauteur(q) + dessus) as f32,
                q[1] as f32,
            ));
        }
    }
    let q = if ferme { pts[0] } else { pts[n - 1] };
    v.push(Vec3::new(
        q[0] as f32,
        (terrain.hauteur(q) + dessus) as f32,
        q[1] as f32,
    ));
    v
}

/// Contour d'un bâtiment (au sol et au toit) ; pour un bâtiment modélisé, flèche de sa façade avant (+Z du modèle : convention des modèles
/// du jeu, `MODEL_FRONT` de Godot 4).
fn contour_batiment(
    g: &mut Reperes,
    terrain: &mcf_carte::relief::Relief,
    b: &mcf_carte::Batiment,
    assise: Option<&mcf_carte::fondations::Assise>,
    couleur: Color,
) {
    // Fondation (F2 c) : contour à la dalle (`y0` de l'assise), comme le modèle posé.
    let base = mcf_monde::rendu::bati::dalle_modele(b, assise, terrain);
    let pts: Vec<Vec3> = b
        .empreinte
        .iter()
        .chain(b.empreinte.first())
        .map(|p| Vec3::new(p[0] as f32, 0.0, p[1] as f32))
        .collect();
    g.linestrip(pts.iter().map(|p| p.with_y(base as f32 + 0.3)), couleur);
    g.linestrip(
        pts.iter().map(|p| p.with_y((base + b.hauteur()) as f32 + 0.3)),
        couleur,
    );
    if let Some(m) = &b.modele {
        let c = b.centre();
        // Demi-profondeur : distance du centre au milieu du côté avant.
        let (a, bb) = (b.empreinte[0], b.empreinte[1]);
        let avant = mcf_carte::batiments::tourner([0.0, 1.0], [0.0, 0.0], m.cap_deg);
        let demi = mcf_geo::distance(c, [(a[0] + bb[0]) * 0.5, (a[1] + bb[1]) * 0.5]).max(1.0);
        let y = base as f32 + 0.4;
        let de = Vec3::new(c[0] as f32, y, c[1] as f32);
        let vers = de + Vec3::new(avant[0] as f32, 0.0, avant[1] as f32) * (demi as f32 + 3.0);
        g.arrow(de, vers, couleur);
    }
}

fn horizontal(c: Vec3) -> Isometry3d {
    Isometry3d::new(c, Quat::from_rotation_arc(Vec3::Z, Vec3::Y))
}

#[allow(clippy::too_many_arguments)]
fn dessiner(
    mut plan: Gizmos<GizmosPlan>,
    mut trois_d: Gizmos<Gizmos3d>,
    mut dessus_3d: Gizmos<GizmosDessus>,
    mut dessus_plan: Gizmos<GizmosPlanDessus>,
    edition: Res<Edition>,
    orbite: Res<super::camera::Orbite>,
    touches: Res<ButtonInput<KeyCode>>,
    catalogue: Res<super::modeles::Catalogue>,
    calques: Res<Calques>,
    mut projet: ResMut<Projet>,
) {
    let alt = touches.pressed(KeyCode::AltLeft) || touches.pressed(KeyCode::AltRight);
    // Calques : chaque repère n'est dessiné que dans les vues où sa catégorie est visible.
    let vu = |c: Categorie| {
        (
            calques.visible(c, Vue::Plan),
            calques.visible(c, Vue::Perspective),
        )
    };
    // Où regarde la caméra 3D (repère dans le Plan et la mini-carte).
    if edition.disposition != Disposition::Plan {
        let y = projet.carte.manifeste.altitude_max_m as f32 + 30.0;
        let c = orbite.cible.with_y(y);
        let (s, co) = bevy::math::ops::sin_cos(orbite.lacet);
        let avant = Vec3::new(-s, 0.0, -co);
        let droite = Vec3::new(co, 0.0, -s);
        let r = (orbite.distance * 0.25).max(4.0);
        let oeil = c - avant * orbite.distance * bevy::math::ops::cos(orbite.tangage);
        let rouge = Color::srgb(0.9, 0.2, 0.15);
        plan.circle(horizontal(c), r * 0.3, rouge);
        plan.line(oeil, c + avant * r + droite * r, rouge);
        plan.line(oeil, c + avant * r - droite * r, rouge);
    }
    let jaune = Color::srgb(1.0, 0.82, 0.1);
    let rouge = Color::srgb(0.95, 0.15, 0.1);
    let violet = Color::srgb(0.65, 0.3, 0.95);
    let carte = &mut projet.carte;
    let (coin, fin) = carte.manifeste.bornes();
    let affectations = carte.quartiers.affectations.clone();
    let zones = carte.quartiers.zones.clone();
    let contours: Vec<_> = carte.contours.contours.values().cloned().collect();
    // Seuls les bâtiments en conflit ou sélectionnés sont dessinés ici : copier toute la carte à chaque image
    // coûtait des dizaines de millisecondes.
    let selection_bati: &[Id] = match &edition.selection {
        Selection::Batiments(ids) => ids,
        _ => &[],
    };
    let batiments: std::collections::HashMap<Id, mcf_carte::Batiment> = edition
        .conflits
        .iter()
        .chain(selection_bati)
        .filter_map(|id| carte.batiments.get(id).map(|b| (*id, b.clone())))
        .collect();
    let profils = carte.manifeste.profils;
    let lignes: Vec<(Id, Vec<P2>)> = carte
        .reseau
        .lignes_electriques
        .iter()
        .map(|(id, l)| (*id, l.points.clone()))
        .collect();
    let paysage = carte.paysage.clone();
    let controle_sel = match &edition.selection {
        Selection::Troncon(id) => carte
            .reseau
            .troncons
            .get(id)
            .filter(|t| !t.verrou)
            .and_then(|t| carte.reseau.controle(t)),
        _ => None,
    };
    // Calque de référence actif : son cadre, au-dessus des images (Plan).
    let alt_dessus = carte.manifeste.altitude_max_m as f32 + 25.0;
    let mut dessus = Reperes {
        d3: &mut dessus_3d,
        plan: &mut dessus_plan,
        y_plan: (carte.manifeste.altitude_max_m + REPERES_PLAN_M) as f32,
    };
    // Aimant géométrique : carré (sommet), croix (intersection), triangle (segment), de la taille de la tolérance.
    if let Some((a, tolerance)) = edition.aimant_vise {
        let h = carte.derive().terrain.hauteur(a.point) as f32 + 0.3;
        let c = Vec3::new(a.point[0] as f32, h, a.point[1] as f32);
        let r = (tolerance as f32 * 0.6).max(0.2);
        let cyan = Color::srgb(0.1, 0.9, 1.0);
        let pt = |dx: f32, dz: f32| c + Vec3::new(dx * r, 0.0, dz * r);
        match a.genre {
            super::accroche::Genre::Sommet => {
                dessus.linestrip(
                    [pt(-1., -1.), pt(1., -1.), pt(1., 1.), pt(-1., 1.), pt(-1., -1.)],
                    cyan,
                );
            }
            super::accroche::Genre::Intersection => {
                dessus.linestrip([pt(-1., -1.), pt(1., 1.)], cyan);
                dessus.linestrip([pt(-1., 1.), pt(1., -1.)], cyan);
            }
            super::accroche::Genre::Segment => {
                dessus.linestrip([pt(0., -1.), pt(1., 0.8), pt(-1., 0.8), pt(0., -1.)], cyan);
            }
        }
    }
    if let Some(r) = edition.reference_active.and_then(|id| {
        super::references::references_affichees(carte, &edition)
            .into_iter()
            .find(|(i, _)| *i == id)
    }) {
        let c =
            r.1.coins()
                .map(|q| Vec3::new(q[0] as f32, alt_dessus, q[1] as f32));
        plan.linestrip([c[0], c[1], c[2], c[3], c[0]], Color::srgb(0.95, 0.45, 0.1));
    }
    // Bâtiments sélectionnés (aperçu d'un geste compris) et leur assise sur le relief source (F2 c) : calculés avant
    // l'emprunt des dérivés de la carte.
    let selection_bati: Vec<(mcf_carte::Batiment, Option<mcf_carte::fondations::Assise>)> =
        match &edition.selection {
            Selection::Batiments(ids) => {
                let apercu = super::gizmo::apercu(&edition, alt);
                ids.iter()
                    .filter_map(|id| batiments.get(id))
                    .map(|b| {
                        let mut b = b.clone();
                        if let Some(t) = &apercu
                            && !b.verrou
                        {
                            b.transformer(t);
                        }
                        let a = mcf_carte::fondations::Assise::de(&b, &carte.relief);
                        (b, a)
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
    let d = carte.derive();
    let terrain = &d.terrain;
    // Limites de la carte.
    let y = 0.0;
    plan.linestrip(
        [
            Vec3::new(coin[0] as f32, y, coin[1] as f32),
            Vec3::new(fin[0] as f32, y, coin[1] as f32),
            Vec3::new(fin[0] as f32, y, fin[1] as f32),
            Vec3::new(coin[0] as f32, y, fin[1] as f32),
            Vec3::new(coin[0] as f32, y, coin[1] as f32),
        ],
        Color::srgb(0.2, 0.2, 0.2),
    );
    // Quartiers en 3D : contours posés au sol.
    let quartiers_3d = vu(Categorie::Quartiers).1;
    for a in affectations.values().filter(|_| quartiers_3d) {
        if let Some(i) = mcf_carte::ilots::ilot_en(&d.ilots, a.repere) {
            let poly = i.interieur.as_ref().unwrap_or(&i.contour);
            let c = a.famille.couleur_plan();
            trois_d.linestrip(drape(terrain, poly, true, 0.4), Color::srgb_u8(c[0], c[1], c[2]));
        }
    }
    for z in zones.values().filter(|_| quartiers_3d) {
        let c = z.famille.couleur_plan();
        trois_d.linestrip(
            drape(terrain, &z.polygone, true, 0.4),
            Color::srgb_u8(c[0], c[1], c[2]),
        );
    }
    // Réseau électrique : dans le Plan au-dessus des routes, en 3D posé sur le sol (un trait, rien de généré).
    let [r, v, b] = mcf_carte::reseau::COULEUR_ELECTRIQUE;
    let orange = Color::srgb_u8(r, v, b);
    let (elec_plan, elec_3d) = vu(Categorie::ReseauElectrique);
    for (_, pts) in lignes.iter().filter(|_| elec_plan || elec_3d) {
        let sol = drape(terrain, pts, false, 1.0);
        let y = dessus.y_plan - 2.0;
        if elec_plan {
            dessus.plan.linestrip(sol.iter().map(|p| p.with_y(y)), orange);
        }
        if elec_3d {
            trois_d.linestrip(sol, orange);
        }
    }
    // Marqueurs : un piquet coloré surmonté d'un losange (3D), une pastille (Plan).
    let (marq_plan, marq_3d) = vu(Categorie::Marqueurs);
    for (id, m) in paysage.marqueurs.iter().filter(|_| marq_plan || marq_3d) {
        let [r, v, b] = m.couleur;
        let choisi = edition.selection == Selection::Marqueur(*id);
        let c = if choisi { jaune } else { Color::srgb_u8(r, v, b) };
        let sol = terrain.hauteur(m.position) as f32;
        let base = Vec3::new(m.position[0] as f32, sol, m.position[1] as f32);
        let haut = base + Vec3::Y * 5.0;
        if marq_3d {
            trois_d.line(base, haut, c);
        }
        for k in (0..4).filter(|_| marq_3d) {
            let a = k as f32 * std::f32::consts::FRAC_PI_2;
            let (s1, c1) = bevy::math::ops::sin_cos(a);
            let (s2, c2) = bevy::math::ops::sin_cos(a + std::f32::consts::FRAC_PI_2);
            let (p1, p2) = (
                haut + Vec3::new(c1, 0.0, s1) * 0.8,
                haut + Vec3::new(c2, 0.0, s2) * 0.8,
            );
            trois_d.line(p1, p2, c);
            trois_d.line(p1, haut + Vec3::Y * 1.2, c);
            trois_d.line(p1, haut - Vec3::Y * 1.2, c);
        }
        if marq_plan {
            let centre = base.with_y(dessus.y_plan);
            dessus
                .plan
                .circle(horizontal(centre), if choisi { 4.0 } else { 3.0 }, c);
            dessus.plan.circle(horizontal(centre), 1.0, c);
        }
    }
    // Grottes : dans le Plan, l'axe et les deux parois en brun (souterrain) ; en 3D, l'axe au sol de la grotte.
    let (eau_plan, eau_3d) = vu(Categorie::Rivieres);
    for (id, gr) in paysage.grottes.iter().filter(|_| eau_plan || eau_3d) {
        let [r, v, b] = gr.genre.couleur();
        let couleur = if edition.selection == Selection::Grotte(*id) {
            jaune
        } else {
            Color::srgb_u8(r, v, b)
        };
        let geo = gr.geo();
        let y = dessus.y_plan - 3.0;
        let a_plat = |pts: &[P2]| {
            pts.iter()
                .map(move |q| Vec3::new(q[0] as f32, y, q[1] as f32))
                .collect::<Vec<_>>()
        };
        if eau_plan {
            dessus.plan.linestrip(a_plat(&geo.axe), couleur);
        }
        for cote in [geo.demi_largeur, -geo.demi_largeur]
            .into_iter()
            .filter(|_| eau_plan)
        {
            dessus
                .plan
                .linestrip(a_plat(&mcf_geo::decaler(&geo.axe, cote)), couleur.with_alpha(0.6));
        }
        if eau_3d {
            trois_d.linestrip(
                geo.axe
                    .iter()
                    .zip(&geo.sols)
                    .map(|(q, s)| Vec3::new(q[0] as f32, *s as f32 + 0.2, q[1] as f32)),
                couleur,
            );
        }
    }
    // Rivière sélectionnée : son axe et ses points (poignées).
    let points_paysage: Option<Vec<P2>> = match &edition.selection {
        Selection::Riviere(id) => paysage.rivieres.get(id).map(|r| r.points.clone()),
        Selection::Grotte(id) => paysage.grottes.get(id).map(|g| g.points.clone()),
        _ => None,
    };
    if let Selection::Riviere(id) = &edition.selection
        && let Some((_, profil)) = d.rivieres.get(id)
    {
        let axe: Vec<Vec3> = profil
            .axe
            .iter()
            .zip(&profil.eau)
            .map(|(q, e)| Vec3::new(q[0] as f32, *e as f32 + 0.3, q[1] as f32))
            .collect();
        dessus.linestrip(axe, jaune);
        for &(haut, pied) in &profil.cascades {
            for i in [haut, pied] {
                let q = profil.axe[i];
                let c = Vec3::new(q[0] as f32, profil.eau[i] as f32 + 0.4, q[1] as f32);
                dessus.circle(horizontal(c), 2.5, Color::WHITE);
            }
        }
    }
    if let Some(mut pts) = points_paysage {
        if let Some(Glisse {
            cible: CibleGlisse::PointPaysage { index, .. },
            actuel,
            ..
        }) = edition.glisse
            && let Some(q) = pts.get_mut(index)
        {
            *q = actuel;
            dessus.linestrip(drape(terrain, &pts, false, 0.8), Color::WHITE);
        }
        for (i, q) in pts.iter().enumerate() {
            let c = Vec3::new(q[0] as f32, (terrain.hauteur(*q) + 0.8) as f32, q[1] as f32);
            dessus.circle(horizontal(c), 2.0, if i == 0 { Color::WHITE } else { jaune });
        }
    }
    // Contours nommés (entrées de souterrain).
    for c in &contours {
        dessus.linestrip(drape(terrain, &c.polygone, true, 0.5), violet);
    }
    // Conflits bâti / routes.
    for id in &edition.conflits {
        if let Some(b) = batiments.get(id) {
            dessus.linestrip(drape(terrain, &b.empreinte, true, 0.6), rouge);
        }
    }
    // Sélection.
    match &edition.selection {
        Selection::Batiments(_) => {
            for (b, a) in &selection_bati {
                contour_batiment(&mut dessus, terrain, b, a.as_ref(), jaune);
            }
        }
        Selection::Troncon(id) => {
            if controle_sel.is_some()
                && let Some(g) = d.geo.troncons.get(id)
            {
                dessus.linestrip(drape(terrain, &g.axe, false, 0.6), jaune);
            }
            if let Some((mut pts, _)) = controle_sel {
                if let Some(Glisse {
                    cible: CibleGlisse::Poignee { index, .. },
                    actuel,
                    ..
                }) = edition.glisse
                    && let Some(q) = pts.get_mut(index)
                {
                    *q = actuel;
                    dessus.linestrip(drape(terrain, &pts, false, 0.6), Color::WHITE);
                }
                let survol = edition.poignee_survolee.filter(|_| edition.glisse.is_none());
                for (i, q) in pts.iter().enumerate() {
                    let c = Vec3::new(
                        q[0] as f32,
                        (terrain.hauteur(*q) + DESSUS_POIGNEE_M) as f32,
                        q[1] as f32,
                    );
                    let extremite = i == 0 || i + 1 == pts.len();
                    let couleur = if extremite { Color::WHITE } else { jaune };
                    dessus.circle(horizontal(c), RAYON_POIGNEE_M, couleur);
                    // Point survolé : celui que le clic prendra (double cercle cyan).
                    if survol == Some(i) {
                        let cyan = Color::srgb(0.2, 0.9, 1.0);
                        dessus.circle(horizontal(c), RAYON_POIGNEE_M * 1.5, cyan);
                        dessus.circle(horizontal(c), RAYON_POIGNEE_M * 0.5, cyan);
                    }
                }
            }
        }
        Selection::LigneElectrique(id) => {
            if let Some((_, pts)) = lignes.iter().find(|(i, _)| i == id) {
                dessus.linestrip(drape(terrain, pts, false, 1.2), jaune);
                for q in pts {
                    let c = Vec3::new(q[0] as f32, (terrain.hauteur(*q) + 1.2) as f32, q[1] as f32);
                    dessus.circle(horizontal(c), 1.5, jaune);
                }
            }
        }
        Selection::Quartier(id) => {
            let poly = affectations
                .get(id)
                .and_then(|a| mcf_carte::ilots::ilot_en(&d.ilots, a.repere))
                .map(|i| i.contour.clone())
                .or_else(|| zones.get(id).map(|z| z.polygone.clone()));
            if let Some(mut poly) = poly {
                // Zone libre : sommets en poignées, aperçu pendant le glisser.
                if zones.contains_key(id) {
                    if let Some(Glisse {
                        cible: CibleGlisse::SommetZone { zone, index },
                        actuel,
                        ..
                    }) = edition.glisse
                        && zone == *id
                        && let Some(q) = poly.get_mut(index)
                    {
                        *q = actuel;
                    }
                    for q in &poly {
                        let c = Vec3::new(q[0] as f32, (terrain.hauteur(*q) + 0.6) as f32, q[1] as f32);
                        dessus.circle(horizontal(c), 2.0, Color::WHITE);
                    }
                }
                dessus.linestrip(drape(terrain, &poly, true, 0.6), jaune);
            }
        }
        // Objets de décor : dessinés par `decor` ; plante : cercle du gizmo ; paysage : plus haut.
        Selection::Rien
        | Selection::Objets(_)
        | Selection::Plante(_)
        | Selection::Marqueur(_)
        | Selection::Riviere(_)
        | Selection::Grotte(_) => {}
    }
    // Tracé ou zone en cours, avec la position du curseur.
    let mut pts = edition.points.clone();
    if let Some((p, _)) = edition.curseur
        && !pts.is_empty()
        && !(edition.outil == Outil::Mesurer && edition.mesure_figee)
    {
        // Avec l'aimant, l'aperçu suit le point accroché (le point qui sera posé).
        pts.push(edition.aimant_vise.map_or(p, |(a, _)| a.point));
    }
    match edition.outil {
        Outil::Mesurer if pts.len() >= 2 => {
            let cyan = Color::srgb(0.2, 0.95, 1.0);
            dessus.linestrip(drape(terrain, &pts, false, 0.8), cyan);
            if pts.len() >= 3 {
                // Bord de fermeture de la surface, plus pâle.
                let fermeture = [pts[pts.len() - 1], pts[0]];
                dessus.linestrip(drape(terrain, &fermeture, false, 0.8), cyan.with_alpha(0.35));
            }
        }
        Outil::Tracer if pts.len() >= 2 => {
            // Aperçu exact : mêmes fonctions que le noyau (arrondis par défaut de la classe, profil en travers).
            let rayons: Vec<f64> = (0..pts.len())
                .map(|i| {
                    if i == 0 || i + 1 == pts.len() {
                        0.0
                    } else {
                        mcf_carte::reseau::rayon_defaut(edition.classe)
                    }
                })
                .collect();
            let axe = mcf_geo::discretiser(&pts, &rayons, 0.25);
            for b in mcf_geo::bandes(&axe, profils.get(edition.classe)) {
                dessus.linestrip(drape(terrain, &b.gauche, false, 0.5), Color::WHITE);
                dessus.linestrip(drape(terrain, &b.droite, false, 0.5), Color::WHITE);
            }
            dessus.linestrip(drape(terrain, &axe, false, 0.5), jaune);
        }
        Outil::ZoneLibre if pts.len() >= 2 => {
            dessus.linestrip(drape(terrain, &pts, true, 0.5), jaune);
        }
        Outil::ZoneSol(s) if pts.len() >= 2 => {
            dessus.linestrip(drape(terrain, &pts, true, 0.5), couleur_sol(s));
        }
        Outil::LigneElectrique if pts.len() >= 2 => {
            dessus.linestrip(drape(terrain, &pts, false, 1.0), orange);
        }
        Outil::Riviere if pts.len() >= 2 => {
            let bleu = Color::srgb(0.3, 0.6, 1.0);
            let w = edition.largeur_riviere * 0.5;
            dessus.linestrip(drape(terrain, &pts, false, 0.6), bleu);
            for cote in [w, -w] {
                dessus.linestrip(
                    drape(terrain, &mcf_geo::decaler(&pts, cote), false, 0.6),
                    bleu.with_alpha(0.6),
                );
            }
        }
        Outil::Grotte if pts.len() >= 2 => {
            let [r, v, b] = edition.genre_souterrain.couleur();
            let brun = Color::srgb_u8(r, v, b);
            let w = edition.largeur_grotte * 0.5;
            dessus.linestrip(drape(terrain, &pts, false, 0.6), brun);
            for cote in [w, -w] {
                dessus.linestrip(
                    drape(terrain, &mcf_geo::decaler(&pts, cote), false, 0.6),
                    brun.with_alpha(0.6),
                );
            }
        }
        Outil::Marqueur => {
            if let Some((p, h)) = edition.curseur {
                let [r, v, b] = edition.couleur_marqueur;
                let base = Vec3::new(p[0] as f32, h as f32, p[1] as f32);
                dessus
                    .d3
                    .line(base, base + Vec3::Y * 5.0, Color::srgb_u8(r, v, b));
                dessus.circle(horizontal(base + Vec3::Y * 0.3), 3.0, Color::srgb_u8(r, v, b));
            }
        }
        Outil::CalerReference if pts.len() >= 2 => {
            // Segment entre les deux repères (le second suit le curseur tant qu'il n'est pas posé).
            let (a, b) = (pts[0], pts[1]);
            let y = alt_dessus;
            plan.line(
                Vec3::new(a[0] as f32, y, a[1] as f32),
                Vec3::new(b[0] as f32, y, b[1] as f32),
                rouge,
            );
        }
        Outil::Poser(i) => {
            if let (Some((p, _)), Some(f)) = (edition.curseur, catalogue.fiches.get(i)) {
                contour_batiment(
                    &mut dessus,
                    terrain,
                    &f.batiment(p, edition.cap_pose),
                    None,
                    Color::WHITE,
                );
            }
        }
        Outil::Pinceau(_) => {
            if let Some((p, h)) = edition.curseur {
                let c = Vec3::new(p[0] as f32, h as f32 + 0.5, p[1] as f32);
                dessus.circle(horizontal(c), edition.rayon as f32, jaune);
                dessus.circle(horizontal(c), (edition.rayon * 0.5) as f32, jaune.with_alpha(0.4));
            }
        }
        Outil::PeindreNature(b) => {
            if let Some((p, _)) = edition.curseur {
                let cercle = |r: f64| -> Vec<P2> {
                    (0..=48)
                        .map(|i| {
                            let a = i as f64 / 48.0 * std::f64::consts::TAU;
                            [p[0] + r * a.cos(), p[1] + r * a.sin()]
                        })
                        .collect()
                };
                let rayon = edition.nature_rayon;
                match b {
                    // Pinceau : plein sur la moitié intérieure (voir `CoucheDensite::peindre`), fondu ensuite.
                    Some(_) => {
                        let couleur = Color::srgb(0.35, 0.85, 0.35);
                        dessus.linestrip(drape(terrain, &cercle(rayon), false, 0.3), couleur);
                        dessus.linestrip(
                            drape(terrain, &cercle(rayon * 0.5), false, 0.3),
                            couleur.with_alpha(0.5),
                        );
                    }
                    // Gomme (bord net) : cercle plein = rayon réglé, tout y part dans l'image ; cercle clair = portée
                    // réelle (`portee_gomme`), des plantes peuvent partir jusque-là à la régénération.
                    None => {
                        let couleur = Color::srgb(0.9, 0.4, 0.3);
                        dessus.linestrip(drape(terrain, &cercle(rayon), false, 0.3), couleur);
                        dessus.linestrip(
                            drape(terrain, &cercle(super::nature::portee_gomme(rayon)), false, 0.3),
                            couleur.with_alpha(0.45),
                        );
                    }
                }
            }
        }
        Outil::PeindreSol(s) => {
            if let Some((p, _)) = edition.curseur {
                // Cercles drapés sur le relief : le pinceau peint le sol tel qu'il est.
                let cercle = |r: f64| -> Vec<P2> {
                    (0..=48)
                        .map(|i| {
                            let a = i as f64 / 48.0 * std::f64::consts::TAU;
                            [p[0] + r * a.cos(), p[1] + r * a.sin()]
                        })
                        .collect()
                };
                let couleur = couleur_sol(s);
                dessus.linestrip(drape(terrain, &cercle(edition.sol_rayon), false, 0.3), couleur);
                let interieur = edition.sol_rayon * edition.sol_durete;
                if interieur > 0.3 {
                    dessus.linestrip(
                        drape(terrain, &cercle(interieur), false, 0.3),
                        couleur.with_alpha(0.5),
                    );
                }
            }
        }
        _ => {}
    }
    super::releve::dessiner(&mut plan, dessus.d3, &edition, terrain, alt_dessus);
    for q in &edition.points {
        let c = Vec3::new(q[0] as f32, (terrain.hauteur(*q) + 0.5) as f32, q[1] as f32);
        dessus.circle(horizontal(c), 1.2, jaune);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangle_sans_les_categories_verrouillees_ou_cachees() {
        let mut c = Carte::nouvelle(mcf_carte::Manifeste::nouveau("t", 512.0)).expect("carte");
        let objet = c.poser_objet("floor_4x4", [10.0, 10.0], 0.0).expect("poser");
        let (_, objets) = candidats_rectangle(&c, Filtre::TOUT);
        assert_eq!(objets.iter().map(|(id, _)| *id).collect::<Vec<_>>(), vec![objet]);
        // Bâti verrouillé : le décor passe toujours.
        let mut calques = Calques::default();
        calques.verrouiller(Categorie::Bati);
        let (bats, objets) = candidats_rectangle(&c, calques.filtre(Some(Vue::Plan)));
        assert!(bats.is_empty());
        assert_eq!(objets.len(), 1);
        // Décor caché en 3D : rien en 3D, toujours là dans le Plan.
        let mut calques = Calques::default();
        calques.cacher(Categorie::Decor, Vue::Perspective);
        assert!(
            candidats_rectangle(&c, calques.filtre(Some(Vue::Perspective)))
                .1
                .is_empty()
        );
        assert_eq!(
            candidats_rectangle(&c, calques.filtre(Some(Vue::Plan))).1.len(),
            1
        );
    }

    #[test]
    fn point_de_route_le_plus_proche_dans_son_rayon() {
        // (indice, distance au curseur, rayon de prise) en pixels.
        let c = [(0, 9.0, 14.0), (1, 4.0, 14.0), (2, 30.0, 40.0), (3, 15.0, 14.0)];
        assert_eq!(
            plus_proche_dans_rayon(c.into_iter()),
            Some(1),
            "le plus proche, pas le premier"
        );
        // Cercle dessiné grand à l'écran (vue rapprochée) : un clic sur son bord le prend.
        assert_eq!(
            plus_proche_dans_rayon([(3, 15.0, 14.0), (2, 30.0, 40.0)].into_iter()),
            Some(2)
        );
        assert_eq!(plus_proche_dans_rayon([(3, 15.0, 14.0)].into_iter()), None);
        assert_eq!(plus_proche_dans_rayon(std::iter::empty()), None);
    }
    use crate::conception::gizmo::{Aimant, Poignee, Saisie};
    use bevy::math::DVec2;

    fn projet(taille_m: f64) -> Projet {
        Projet {
            carte: Carte::nouvelle(mcf_carte::Manifeste::nouveau("t", taille_m)).expect("carte"),
            message: String::new(),
            erreur: false,
            nouvelles: Vec::new(),
        }
    }

    fn fleche_x(pivot: P2) -> CibleGlisse {
        CibleGlisse::Gizmo(Saisie {
            poignee: Poignee::AxeX,
            pivot,
            px_par_m_y: Vec2::ZERO,
            centre_px: Vec2::ZERO,
            signe: 1.0,
        })
    }

    /// Geste relâché après un glisser (le curseur a quitté le seuil) de `dx` mètres sur X depuis `depart`.
    fn glisser(p: &mut Projet, e: &Edition, depart: P2, dx: f64, cible: CibleGlisse) {
        let g = Glisse {
            actuel: [depart[0] + dx, depart[1]],
            bouge: true,
            ..Glisse::nouveau(depart, Vec2::ZERO, cible)
        };
        appliquer_glisse(p, e, g, false);
    }

    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcf_editeur_mm_{nom}_{}", Id::nouveau()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// Retour d'Aroun : sans aimant, un objet déplacé d'un demi-millimètre revenait à sa place (seuil de 5 cm au
    /// relâchement). Aimant coupé, +1 mm puis +0,5 mm sur X, par le glisser de l'objet puis par la flèche X du
    /// gizmo, au bord d'une carte de 32 km (là où les f32 n'ont plus que ~1 mm de pas) et près de l'origine :
    /// les déplacements restent après enregistrement et relecture de la carte.
    #[test]
    fn deplacement_au_millimetre_garde_apres_sauvegarde() {
        for (nom, taille, x, z) in [
            ("bord", 32_000.0, 15_987.3, -15_432.1),
            ("origine", 512.0, 1.3, -2.1),
        ] {
            let mut p = projet(taille);
            let id = p.carte.poser_objet("banc", [x, z], 0.0).expect("poser");
            p.carte
                .transformer_objets(
                    &[id],
                    &mcf_carte::Transformation {
                        dy_m: 42.0,
                        ..Default::default()
                    },
                )
                .expect("hauteur");
            let e = Edition {
                selection: Selection::Objets(vec![id]),
                aimant: Aimant {
                    actif: false,
                    ..Aimant::default()
                },
                ..Edition::default()
            };
            let mut attendu = x;
            for cible in [CibleGlisse::Objets, fleche_x([x, z])] {
                for dx in [0.001, 0.0005] {
                    let depart = p.carte.decor[&id].position;
                    glisser(&mut p, &e, depart, dx, cible);
                    attendu += dx;
                    let ecart = (p.carte.decor[&id].position[0] - attendu).abs();
                    assert!(
                        ecart <= 1e-7,
                        "{nom} : {dx} m sur X perdu au relâchement (écart {ecart} m)"
                    );
                }
            }
            let d = dossier(nom);
            p.carte.enregistrer(Some(&d)).expect("enregistrer");
            let relu = Carte::ouvrir(&d).expect("ouvrir").decor[&id].clone();
            let _ = std::fs::remove_dir_all(&d);
            let ecart_x = (relu.position[0] - attendu).abs();
            eprintln!(
                "{nom} : x relu {:.6} m, attendu {attendu:.6} m, écart {:.6} mm",
                relu.position[0],
                ecart_x * 1e3
            );
            assert!(ecart_x <= 1e-4, "{nom} : écart {ecart_x} m après relecture");
            assert!(
                (relu.position[0] - x - 0.003).abs() <= 1e-4,
                "{nom} : 3 mm en tout"
            );
            assert!((relu.position[1] - z).abs() <= 1e-9, "{nom} : Z inchangé");
            assert_eq!(relu.decalage_y_m, 42.0, "{nom} : hauteur inchangée");
        }
    }

    /// Un appui sans mouvement (curseur resté dans le seuil de départ) ne déplace rien, même si le point visé au
    /// sol a un peu bougé ; aimant en marche, les crans restent ceux d'avant (non-régression).
    #[test]
    fn clic_sans_effet_et_crans_de_l_aimant_inchanges() {
        let mut p = projet(512.0);
        let id = p.carte.poser_objet("banc", [1.3, -2.1], 0.0).expect("poser");
        let mut e = Edition {
            selection: Selection::Objets(vec![id]),
            aimant: Aimant {
                actif: false,
                ..Aimant::default()
            },
            ..Edition::default()
        };
        for cible in [CibleGlisse::Objets, fleche_x([1.3, -2.1])] {
            let g = Glisse {
                actuel: [1.35, -2.1],
                ..Glisse::nouveau([1.3, -2.1], Vec2::ZERO, cible)
            };
            appliquer_glisse(&mut p, &e, g, false);
            assert_eq!(p.carte.decor[&id].position, [1.3, -2.1], "clic : rien ne bouge");
        }
        // Aimant en marche (pas de 10 cm) : 1 mm est absorbé, 12 cm donnent 10 cm, Alt libère.
        e.aimant = Aimant::default();
        for cible in [CibleGlisse::Objets, fleche_x([1.3, -2.1])] {
            let avant = p.carte.decor[&id].position[0];
            glisser(&mut p, &e, [1.3, -2.1], 0.001, cible);
            assert_eq!(
                p.carte.decor[&id].position[0], avant,
                "cran de 10 cm : 1 mm absorbé"
            );
            glisser(&mut p, &e, [1.3, -2.1], 0.12, cible);
            let d = p.carte.decor[&id].position[0] - avant;
            assert!((d - 0.1).abs() < 1e-9, "cran de 10 cm : {d}");
        }
        let avant = p.carte.decor[&id].position[0];
        let g = Glisse {
            actuel: [1.3005, -2.1],
            bouge: true,
            ..Glisse::nouveau([1.3, -2.1], Vec2::ZERO, CibleGlisse::Objets)
        };
        appliquer_glisse(&mut p, &e, g, true);
        assert!(
            (p.carte.decor[&id].position[0] - avant - 0.0005).abs() < 1e-9,
            "Alt : libre"
        );
    }

    /// Le seuil de départ se mesure à l'écran ; Maj donne un mouvement dix fois plus fin, sans saut quand on
    /// l'appuie en plein geste ; sans Maj, le point suit exactement le curseur.
    #[test]
    fn seuil_a_l_ecran_et_mouvement_fin() {
        let depart = [15_987.3, -15_432.1];
        let mut g = Glisse::nouveau(depart, Vec2::new(500.0, 400.0), CibleGlisse::Objets);
        let mut brut = (None, None);
        // 3 px : encore un clic.
        suivre_curseur(
            &mut g,
            &mut brut,
            Some(Vec2::new(503.0, 400.0)),
            Some([depart[0] + 0.015, depart[1]]),
            false,
        );
        assert!(!g.bouge);
        assert_eq!(
            g.actuel,
            [depart[0] + 0.015, depart[1]],
            "sans Maj : le point suit le curseur"
        );
        // 5 px : glisser.
        suivre_curseur(
            &mut g,
            &mut brut,
            Some(Vec2::new(505.0, 400.0)),
            Some([depart[0] + 0.025, depart[1]]),
            false,
        );
        assert!(g.bouge);
        // Maj appuyé : 10 mm de plus au sol n'en donnent qu'un, à partir de là où l'on était (pas de saut).
        suivre_curseur(
            &mut g,
            &mut brut,
            Some(Vec2::new(507.0, 400.0)),
            Some([depart[0] + 0.035, depart[1]]),
            true,
        );
        assert!(
            (g.actuel[0] - (depart[0] + 0.026)).abs() < 1e-9,
            "{}",
            g.actuel[0] - depart[0]
        );
        assert!((g.ecran[1].x - 505.2).abs() < 1e-3, "{}", g.ecran[1].x);
        // Maj lâché : on repart au même pas que le curseur.
        suivre_curseur(
            &mut g,
            &mut brut,
            Some(Vec2::new(509.0, 400.0)),
            Some([depart[0] + 0.045, depart[1]]),
            false,
        );
        assert!((g.actuel[0] - (depart[0] + 0.036)).abs() < 1e-9);
        // Le rectangle de sélection suit toujours le curseur.
        let mut r = Glisse::nouveau(
            depart,
            Vec2::new(10.0, 10.0),
            CibleGlisse::Rectangle { ajouter: false },
        );
        let mut brut = (None, None);
        suivre_curseur(&mut r, &mut brut, Some(Vec2::new(40.0, 30.0)), None, true);
        assert_eq!(r.ecran[1], Vec2::new(40.0, 30.0));
    }

    /// Caméra 3D d'essai (45°, 1600 × 900, comme l'éditeur) à la distance minimale de l'orbite (5 m) d'une cible.
    fn camera_essai() -> Camera {
        let mut cam = Camera::default();
        cam.computed.clip_from_view =
            bevy::camera::CameraProjection::get_clip_from_view(&PerspectiveProjection {
                fov: std::f32::consts::FRAC_PI_4,
                aspect_ratio: 1600.0 / 900.0,
                near: 0.5,
                ..default()
            });
        cam.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(1600, 900),
            scale_factor: 1.0,
        });
        cam
    }

    /// Point visé au sol (relatif à `cible`) par le curseur en `(x, 450)`, avec le rayon précis ou celui de Bevy.
    fn vise(cam: &Camera, cible: Vec3, x: f32, precis: bool) -> DVec2 {
        let (s, c) = bevy::math::ops::sin_cos(0.75);
        let gt = GlobalTransform::from(
            Transform::from_translation(cible + Vec3::new(0.0, s, c) * 5.0).looking_at(cible, Vec3::Y),
        );
        let curseur = Vec2::new(x, 450.0);
        let (o, d) = if precis {
            rayon_precis(cam, &gt, curseur).expect("rayon")
        } else {
            let r = cam.viewport_to_world(&gt, curseur).expect("rayon");
            (r.origin.as_dvec3(), r.direction.as_dvec3())
        };
        let q = o + d * ((f64::from(cible.y) - o.y) / d.y);
        DVec2::new(q.x, q.z) - cible.as_dvec3().xz()
    }

    /// Au bord d'une carte de 32 km, le rayon de `Camera::viewport_to_world` (origine f32) colle le point visé à
    /// une grille d'environ 1 mm ; `rayon_precis` garde exact l'écart parcouru (comparé au même geste près de
    /// l'origine).
    #[test]
    fn rayon_precis_au_bord_de_la_carte() {
        let cam = camera_essai();
        let (pres, loin) = (Vec3::new(1.3, 0.0, -2.1), Vec3::new(15_987.3, 42.0, -15_432.1));
        let mesurer = |precis: bool| {
            // On compare des écarts au premier point (ce que mesure un glisser) : la position de la caméra, f32,
            // décale tout le rayon d'une constante qui ne compte pas.
            let (r0, v0) = (vise(&cam, pres, 800.0, true), vise(&cam, loin, 800.0, precis));
            let (mut pire, mut immobile, mut prec) = (0.0f64, 0, None);
            for k in 0..=400 {
                let x = 800.0 + k as f32 * 0.025;
                let reference = vise(&cam, pres, x, true) - r0;
                let v = vise(&cam, loin, x, precis) - v0;
                pire = pire.max((v - reference).length());
                if prec == Some(v) {
                    immobile += 1;
                }
                prec = Some(v);
            }
            (pire, immobile)
        };
        let (pire_bevy, immobile_bevy) = mesurer(false);
        let (pire, immobile) = mesurer(true);
        let px = vise(&cam, pres, 801.0, true).x - vise(&cam, pres, 800.0, true).x;
        eprintln!(
            "1 px = {:.3} mm au sol à 5 m ; bord de carte, 400 pas de 0,025 px : Bevy écart max {:.3} mm, \
             {immobile_bevy} pas immobiles ; rayon précis écart max {:.6} mm, {immobile} pas immobiles",
            px * 1e3,
            pire_bevy * 1e3,
            pire * 1e3
        );
        assert!(pire < 1e-5, "rayon précis : écart {pire} m");
        assert_eq!(
            immobile, 0,
            "rayon précis : le point suit chaque déplacement du curseur"
        );
    }
}

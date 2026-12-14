//! Vues de caméra en conduite et en vol, par le module partagé `mcf_core::vues` (spec `mcf/docs/camera-vues.md`).
//!
//! C : vue suivante (1re personne, 3e personne proche / moyenne / éloignée, libre). Clic droit maintenu dans la vue
//! 3D : tourner le regard ; molette : distance fine. Vue libre : la caméra reste où elle est quand le véhicule part ;
//! clic droit maintenu + Z Q S D pour la déplacer, A / E pour monter / descendre, Maj = vite. Pendant ce déplacement,
//! ces touches vont à la caméra : les commandes du véhicule sont mises au neutre. Sans clic droit, le curseur reste
//! libre pour les curseurs du tableau.

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    prelude::*,
    window::PrimaryWindow,
};
use mcf_carte::grille::{Grille, boite};
use mcf_core::vues::{Contexte, EntreesVue, EtatVues, Gabarit, Obstacle, PoseCible, Vue};
use mcf_geo::P2;
use mcf_monde::Monde;
use mcf_vehicule::{Commandes, EntreesConduite, VehiculeSimule};
use mcf_vol::{AppareilVol, CommandesVol, entree::EntreesVol};

use super::camera::{Orbite, Vue as VueEditeur, molette, vue_sous};
use super::conduite::{Conduite, VoitureEssai};
use super::pilotage::{HelicoEssai, Pilotage};
use super::{Edition, Projet, ZoneVues};

/// Radians par pixel de souris.
const SENSIBILITE: f32 = 0.004;
/// Gabarit d'un hélicoptère : largeur et hauteur du fuselage (m) ; longueur = diamètre du rotor.
const FUSELAGE_HELICO: (f32, f32) = (2.0, 3.0);

/// Vues de la conduite et du vol.
#[derive(Resource)]
pub struct VuesConduite {
    etat: EtatVues,
    /// Pose imposée à la caméra 3D (conduite ou vol en cours), lue par `camera::appliquer`.
    pub pose: Option<Transform>,
    /// Véhicule ou appareil suivi.
    suivi: Option<Entity>,
    /// Prismes du bâti pour l'anti-mur, refaits quand les bâtiments de la carte changent.
    bati: Option<Bati>,
}

impl Default for VuesConduite {
    fn default() -> Self {
        let mut etat = EtatVues::nouveau(Contexte::Vehicule);
        // Éditeur : la vue libre sert aux vidéos d'Aroun (spec, « Modèle de permissions »).
        etat.libre_autorisee = true;
        Self {
            etat,
            pose: None,
            suivi: None,
            bati: None,
        }
    }
}

/// Bâti de la carte vu par la caméra : un prisme par bâtiment (empreinte, du sol jusqu'au toit), indexé.
struct Bati {
    revision: u64,
    index: Grille,
    empreintes: Vec<Vec<P2>>,
    /// Altitude du toit (m).
    toits: Vec<f64>,
}

impl Bati {
    fn de(carte: &mcf_carte::Carte, monde: &Monde) -> Self {
        let (empreintes, toits): (Vec<Vec<P2>>, Vec<f64>) = carte
            .batiments
            .values()
            .filter(|b| b.empreinte.len() >= 3)
            .map(|b| {
                let sol = monde.hauteur(b.empreinte[0]);
                (b.empreinte.clone(), sol + b.decalage_y_m + b.hauteur())
            })
            .unzip();
        Self {
            revision: carte.revisions.batiments,
            index: Grille::de_polygones(&empreintes, 32.0),
            empreintes,
            toits,
        }
    }

    /// Première paroi d'un prisme coupée par le segment `de` → `vers` (fraction du segment). Le prisme qui
    /// contient `de` est ignoré (la cible peut être dans un bâtiment : parking couvert, empreinte large).
    fn lancer(&self, de: Vec3, vers: Vec3) -> Option<f32> {
        let a = [f64::from(de.x), f64::from(de.z)];
        let b = [f64::from(vers.x), f64::from(vers.z)];
        let mut premier: Option<f64> = None;
        for i in self.index.proches(&boite(&[a, b])) {
            let poly = &self.empreintes[i as usize];
            if mcf_geo::polygone::contient(poly, a) {
                continue;
            }
            let toit = self.toits[i as usize];
            let n = poly.len();
            for k in 0..n {
                let Some(t) = coupe(a, b, poly[k], poly[(k + 1) % n]) else {
                    continue;
                };
                let y = f64::from(de.y) + t * f64::from(vers.y - de.y);
                if y <= toit && premier.is_none_or(|p| t < p) {
                    premier = Some(t);
                }
            }
        }
        premier.map(|t| t as f32)
    }
}

/// Fraction `t` de `[a, b]` où il coupe `[c, d]`, si les deux segments se coupent.
fn coupe(a: P2, b: P2, c: P2, d: P2) -> Option<f64> {
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let q = [c[0] - a[0], c[1] - a[1]];
    let t = (q[0] * s[1] - q[1] * s[0]) / den;
    let u = (q[0] * r[1] - q[1] * r[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

/// Sol et bâti de la carte (la voiture d'essai, elle, traverse encore les bâtiments).
struct SolCarte<'a>(&'a Monde, Option<&'a Bati>, f32);

impl Obstacle for SolCarte<'_> {
    fn lancer(&self, de: Vec3, vers: Vec3) -> Option<f32> {
        let bati = self.1.and_then(|b| b.lancer(de, vers));
        let paroi = self
            .0
            .rayon(
                de.as_dvec3().to_array(),
                (vers - de).as_dvec3().to_array(),
                1.,
                mcf_monde::Roles::TOUS,
            )
            .map(|impact| impact.t as f32);
        bati.into_iter().chain(paroi).min_by(f32::total_cmp)
    }
    fn hauteur_sol(&self, x: f32, z: f32) -> Option<f32> {
        // Interroger le niveau du véhicule avant de relever la caméra. Le rayon
        // depuis la cible arrête ensuite le bras de caméra contre la voûte.
        let p = [f64::from(x), f64::from(self.2) + 1.5, f64::from(z)];
        if let Some(sol) = self.0.sol_sous(p, 8.)
            && matches!(sol.source, mcf_monde::SourceSol::Grotte(_))
        {
            return Some(sol.y as f32);
        }
        Some(self.0.hauteur([p[0], p[2]]) as f32)
    }
}

/// Cible suivie : véhicule terrestre ou hélicoptère.
fn cible(
    conduite: &Conduite,
    pilotage: &Pilotage,
    voitures: &Query<&VehiculeSimule, With<VoitureEssai>>,
    helicos: &Query<&AppareilVol, With<HelicoEssai>>,
) -> Option<(Entity, Contexte, PoseCible)> {
    if let Some((e, Ok(v))) = conduite.voiture().map(|e| (e, voitures.get(e))) {
        let d = v.0.fiche.dimensions_m;
        let pose = PoseCible {
            position: v.0.origine(),
            rotation: v.0.rotation,
            gabarit: Gabarit::Vehicule {
                dimensions: Vec3::new(d[0], d[1], d[2]),
                // Les positions des sockets ne sont pas encore gardées par la fiche : siège déduit des dimensions.
                siege: None,
            },
        };
        return Some((e, Contexte::Vehicule, pose));
    }
    if let Some((e, Ok(a))) = pilotage.appareil().map(|e| (e, helicos.get(e))) {
        let pose = PoseCible {
            position: a.0.origine(),
            rotation: a.0.corps.rotation,
            gabarit: Gabarit::Vehicule {
                dimensions: Vec3::new(
                    FUSELAGE_HELICO.0,
                    FUSELAGE_HELICO.1,
                    2.0 * a.0.fiche.rotor.rayon_m,
                ),
                siege: None,
            },
        };
        return Some((e, Contexte::Vol, pose));
    }
    None
}

/// Entrées, vue suivante, pose de la caméra ; commandes au neutre pendant le déplacement de la vue libre.
#[allow(clippy::too_many_arguments)]
pub(super) fn piloter(
    temps: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    // Regroupées : Bevy accepte 16 paramètres par système.
    (touches, boutons, mouvement, scroll): (
        Res<ButtonInput<KeyCode>>,
        Res<ButtonInput<MouseButton>>,
        Res<AccumulatedMouseMotion>,
        Res<AccumulatedMouseScroll>,
    ),
    zone: Res<ZoneVues>,
    edition: Res<Edition>,
    conduite: Res<Conduite>,
    pilotage: Res<Pilotage>,
    mut projet: ResMut<Projet>,
    mut orbite: ResMut<Orbite>,
    mut vues: ResMut<VuesConduite>,
    voitures: Query<&VehiculeSimule, With<VoitureEssai>>,
    helicos: Query<&AppareilVol, With<HelicoEssai>>,
    mut commandes: Query<&mut Commandes, With<VoitureEssai>>,
    mut commandes_vol: Query<&mut CommandesVol, With<HelicoEssai>>,
) {
    let Some((entite, contexte, pose)) = cible(&conduite, &pilotage, &voitures, &helicos) else {
        vues.pose = None;
        vues.suivi = None;
        return;
    };
    let vues = &mut *vues;
    vues.etat.changer_contexte(contexte);
    if vues.suivi != Some(entite) {
        vues.suivi = Some(entite);
        vues.etat.recadrer();
    }
    let ctrl = touches.pressed(KeyCode::ControlLeft) || touches.pressed(KeyCode::ControlRight);
    if !zone.clavier_ui && !ctrl && touches.just_pressed(KeyCode::KeyC) {
        vues.etat.vue_suivante();
        projet.info(format!("Vue : {} (C pour changer).", vues.etat.vue().nom()));
    }
    let survole = window
        .cursor_position()
        .is_some_and(|c| vue_sous(c, &zone, edition.disposition) == Some(VueEditeur::Perspective));
    let tourne = survole && boutons.pressed(MouseButton::Right);
    let mut entrees = EntreesVue::default();
    if tourne {
        entrees.regard = -mouvement.delta * SENSIBILITE;
    }
    if survole {
        entrees.molette = molette(&scroll);
    }
    let libre = vues.etat.vue() == Vue::Libre;
    if libre && tourne && !zone.clavier_ui {
        let axe = |plus: KeyCode, moins: KeyCode| {
            touches.pressed(plus) as i32 as f32 - touches.pressed(moins) as i32 as f32
        };
        entrees.deplacement = Vec3::new(
            axe(KeyCode::KeyD, KeyCode::KeyA),
            // AZERTY : A (touche physique Q) monte, E descend, comme la caméra libre de l'édition.
            axe(KeyCode::KeyQ, KeyCode::KeyE),
            axe(KeyCode::KeyS, KeyCode::KeyW),
        );
        entrees.vite = touches.pressed(KeyCode::ShiftLeft) || touches.pressed(KeyCode::ShiftRight);
        for mut c in &mut commandes {
            c.accelerateur = 0.0;
            c.frein = 0.0;
            c.direction = 0.0;
        }
        for mut c in &mut commandes_vol {
            c.cyclique = Vec2::ZERO;
            c.palonnier = 0.0;
        }
    }
    let monde = conduite.monde().or(pilotage.monde());
    let dt = temps.delta_secs();
    if let Some(m) = monde
        && vues
            .bati
            .as_ref()
            .is_none_or(|b| b.revision != projet.carte.revisions.batiments)
    {
        vues.bati = Some(Bati::de(&projet.carte, m));
    }
    let t = match monde {
        Some(m) => vues.etat.avancer(
            &pose,
            &entrees,
            dt,
            &SolCarte(m, vues.bati.as_ref(), pose.position.y),
        ),
        None => vues
            .etat
            .avancer(&pose, &entrees, dt, &mcf_core::vues::SansObstacle),
    };
    vues.pose = Some(t);
    // Les autres outils (départ, mini-carte) lisent encore le point visé de l'orbite.
    orbite.cible = pose.position;
}

/// Ordre : après la lecture des commandes (pour les mettre au neutre), avant `camera::appliquer` (PostUpdate).
pub(super) fn configurer(app: &mut App) {
    app.init_resource::<VuesConduite>().add_systems(
        Update,
        piloter
            .after(EntreesConduite)
            .after(EntreesVol)
            .after(super::conduite::basculer)
            .after(super::pilotage::basculer)
            .in_set(crate::moteur::CARTE),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traverser_le_tunnel_dans_les_deux_sens_et_rester_sur_la_montagne() {
        use mcf_carte::{Carte, Manifeste, paysage::GenreSouterrain};
        let mut c = Carte::nouvelle(Manifeste::nouveau("tunnel", 256.)).expect("carte");
        for z in 0..c.relief.nz {
            for x in 0..c.relief.nx {
                let p = c.relief.position(x, z);
                c.relief.h[z * c.relief.nx + x] = (32. - p[1].abs()).clamp(0., 15.) as f32;
            }
        }
        c.creuser_grotte(
            &[[0., -36.], [0., 0.], [0., 36.]],
            GenreSouterrain::Tunnel,
            (10., 6.),
            None,
        )
        .expect("tunnel");
        let m = Monde::depuis_carte(&mut c, &mcf_monde::Options::default()).expect("monde");
        let sous = SolCarte(&m, None, 0.);
        let cible = Vec3::Y * 1.5;
        let haut = mcf_monde::rendu::oeil_promenade(c.derive(), cible, cible + Vec3::Y * 12.);
        assert!((5.5..6.).contains(&haut.y));
        let dehors = cible + Vec3::Z * 40.;
        assert_eq!(
            mcf_monde::rendu::oeil_promenade(c.derive(), cible, dehors),
            dehors
        );
        for sens in [-1., 1.] {
            let mut vues = EtatVues::nouveau(Contexte::Vehicule);
            vues.choisir(Vue::Moyenne);
            for i in -48..=48 {
                let z = i as f32 * sens;
                let pose = PoseCible {
                    position: Vec3::Z * z,
                    rotation: if sens < 0. {
                        Quat::IDENTITY
                    } else {
                        Quat::from_rotation_y(std::f32::consts::PI)
                    },
                    gabarit: Gabarit::Vehicule {
                        dimensions: Vec3::new(1.9, 1.5, 4.5),
                        siege: None,
                    },
                };
                let camera = vues.avancer(&pose, &EntreesVue::default(), 1. / 60., &sous);
                assert!((0.3..6.).contains(&camera.translation.y), "z={z} : {camera:?}");
                assert!((z - camera.translation.z) * sens > 2., "caméra bloquée à {z}");
                let roue = m
                    .rayon([0., 0.6, z as f64], [0., -1., 0.], 1., mcf_monde::Roles::ROUES)
                    .expect("roue");
                assert!(roue.point[1].abs() < 1e-6);
            }
        }
        assert_eq!(SolCarte(&m, None, 15.).hauteur_sol(0., 0.), Some(15.));
        assert!(sous.lancer(Vec3::Y, Vec3::Y * 10.).is_some());
        assert!(
            sous.lancer(Vec3::Y - Vec3::Z * 40., Vec3::Y + Vec3::Z * 40.)
                .is_none()
        );
        assert!(!m.terrain_troue([0., 37.]) && !m.terrain_troue([5.1, 31.]));
    }

    fn cube() -> Bati {
        let empreintes = vec![vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]];
        Bati {
            revision: 0,
            index: Grille::de_polygones(&empreintes, 32.0),
            empreintes,
            toits: vec![10.0],
        }
    }

    #[test]
    fn la_camera_s_arrete_au_mur() {
        let t = cube().lancer(Vec3::new(-5.0, 2.0, 0.0), Vec3::new(5.0, 2.0, 0.0));
        assert!((t.expect("mur touché") - 0.4).abs() < 1e-5);
    }

    #[test]
    fn au_dessus_du_toit_rien() {
        assert!(
            cube()
                .lancer(Vec3::new(-5.0, 12.0, 0.0), Vec3::new(5.0, 12.0, 0.0))
                .is_none()
        );
    }

    #[test]
    fn cible_dans_le_batiment_ignoree() {
        assert!(
            cube()
                .lancer(Vec3::new(0.0, 2.0, 0.0), Vec3::new(5.0, 2.0, 0.0))
                .is_none()
        );
    }
}

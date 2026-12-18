//! Exposition adaptative bornée (consigne C-2026-12-18-E4, essai de la banque de Tolosa) : l'exposition de la
//! caméra passe en douceur de celle de l'extérieur à celle d'un intérieur sombre (hall, sous-sol, salle des coffres).
//!
//! Constat de l'essai (G2) : l'exposition fixe du jeu (EV100 13,8, réglée pour le soleil) rend le sous-sol presque
//! noir ; il faut ≈ 9,5 à l'intérieur.
//!
//! Choix : la cible vient de **volumes posés** ([`ZoneExposition`]), pas d'une mesure de l'image. Une mesure par
//! histogramme (l'`AutoExposure` de Bevy) suit tout ce que la caméra voit : un mur blanc, un néon, la porte ouverte
//! sur la rue. Ici, l'exposition est déterministe (même position = même exposition), elle ne coûte rien au GPU et
//! la carte décide de la clarté de chaque pièce.
//!
//! - [`ExpositionAdaptative`] sur la caméra (elle reçoit `Exposure`). Exposition de dehors : celle du cycle
//!   ([`crate::cycle::rendu::ExpositionDuCycle`], écrite dans [`ExpositionAdaptative::ev100_exterieur`]) ou, sans
//!   cycle, la valeur posée par l'application.
//! - [`ZoneExposition`] sur une entité placée (boîte orientée, `GlobalTransform`) : dedans, la cible est son EV100 ;
//!   dans la bande de [`ZoneExposition::fondu_m`] autour de la boîte, la cible passe de dehors à dedans.
//! - La cible est bornée à `[ev100_min, ev100_max]` (8 à 14 par défaut). La borne ne retire jamais l'exposition du
//!   cycle : la nuit (EV100 ≈ 4), dehors reste à 4 ; seules les zones sont bornées.
//! - Transition : approche exponentielle, ≈ 95 % du chemin en [`ExpositionAdaptative::transition_s`] (1 à 2 s).
//!
//! Le système tourne dans `PostUpdate`, après le cycle (`appliquer_cycle`), avec le `GlobalTransform` de l'image
//! précédente (une image de retard sur la position : invisible, la transition dure plus d'une seconde).

use bevy::math::ops;
use bevy::prelude::*;

use crate::cycle::lumiere::{EV100_MAX, EV100_MIN};

/// Borne basse par défaut de la cible d'une zone (intérieur le plus sombre).
pub const EV100_ZONE_MIN: f32 = 8.0;
/// Borne haute par défaut de la cible d'une zone.
pub const EV100_ZONE_MAX: f32 = 14.0;
/// Durée de transition par défaut (s).
pub const TRANSITION_DEFAUT_S: f32 = 1.5;
/// Durée de transition minimale et maximale (s).
pub const TRANSITION_MIN_S: f32 = 0.1;
/// Durée de transition maximale (s).
pub const TRANSITION_MAX_S: f32 = 10.0;
/// Largeur maximale de la bande de fondu d'une zone (m).
pub const FONDU_MAX_M: f32 = 50.0;

fn fini(v: f32, min: f32, max: f32, defaut: f32) -> f32 {
    if v.is_finite() { v.clamp(min, max) } else { defaut }
}

/// Caméra à exposition adaptative.
#[derive(Component, Debug, Clone, PartialEq)]
#[cfg_attr(feature = "rendu", require(bevy::camera::Exposure))]
pub struct ExpositionAdaptative {
    /// Exposition de dehors (EV100). Écrite par le cycle si la caméra porte aussi `ExpositionDuCycle`.
    pub ev100_exterieur: f32,
    /// Borne basse de la cible d'une zone (EV100).
    pub ev100_min: f32,
    /// Borne haute de la cible d'une zone (EV100).
    pub ev100_max: f32,
    /// Durée de la transition (s) : ≈ 95 % du chemin parcouru. Bornée à [`TRANSITION_MIN_S`] .. [`TRANSITION_MAX_S`].
    pub transition_s: f32,
}

impl Default for ExpositionAdaptative {
    /// Dehors 13,8 (exposition fixe actuelle du jeu), zones entre 8 et 14, transition de 1,5 s.
    fn default() -> Self {
        Self {
            ev100_exterieur: 13.8,
            ev100_min: EV100_ZONE_MIN,
            ev100_max: EV100_ZONE_MAX,
            transition_s: TRANSITION_DEFAUT_S,
        }
    }
}

/// État de l'adaptation, posé par le moteur (lecture : diagnostic, tests).
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct EtatExposition {
    /// Exposition appliquée (EV100) ; `None` avant la première image (la caméra prend la cible sans transition).
    pub ev100: Option<f32>,
    /// Cible de l'image (EV100).
    pub cible: f32,
}

/// Volume intérieur qui force l'exposition : boîte de demi-taille [`ZoneExposition::demi_taille`] centrée sur
/// l'entité, orientée et placée par son `GlobalTransform` (échelle comprise).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct ZoneExposition {
    /// Demi-taille de la boîte (m, repère local).
    pub demi_taille: Vec3,
    /// Exposition dedans (EV100), bornée par la caméra.
    pub ev100: f32,
    /// Bande de fondu autour de la boîte (m) : à cette distance de la boîte, la zone ne compte plus.
    pub fondu_m: f32,
    /// Priorité quand deux zones se recouvrent : la plus haute gagne (à égalité : le poids le plus fort).
    pub priorite: i32,
}

impl ZoneExposition {
    /// Zone de demi-taille `demi_taille` et d'exposition `ev100`, fondu de 2 m, priorité 0.
    pub fn new(demi_taille: Vec3, ev100: f32) -> Self {
        Self {
            demi_taille,
            ev100,
            fondu_m: 2.0,
            priorite: 0,
        }
    }

    /// Poids de la zone pour un point déjà dans le repère local de la boîte : 1 dedans, 0 au-delà du fondu,
    /// décroissance lisse entre les deux. Entrée non finie : 0.
    pub fn poids_local(&self, local: Vec3) -> f32 {
        let demi = self.demi_taille.abs();
        if !(local.is_finite() && demi.is_finite()) {
            return 0.0;
        }
        let dehors = (local.abs() - demi).max(Vec3::ZERO).length();
        let fondu = fini(self.fondu_m, 0.0, FONDU_MAX_M, 0.0);
        if dehors <= 0.0 {
            return 1.0;
        }
        if fondu <= 0.0 || dehors >= fondu {
            return 0.0;
        }
        let x = 1.0 - dehors / fondu;
        x * x * (3.0 - 2.0 * x)
    }
}

impl ExpositionAdaptative {
    /// Bornes `[min, max]` de la cible d'une zone, propres (min ≤ max, valeurs finies).
    pub fn bornes(&self) -> (f32, f32) {
        let a = fini(self.ev100_min, EV100_MIN, EV100_MAX, EV100_ZONE_MIN);
        let b = fini(self.ev100_max, EV100_MIN, EV100_MAX, EV100_ZONE_MAX);
        (a.min(b), a.max(b))
    }

    /// Exposition de dehors propre.
    pub fn exterieur(&self) -> f32 {
        fini(self.ev100_exterieur, EV100_MIN, EV100_MAX, 13.8)
    }

    /// Cible pour une zone gagnante `(ev100 de la zone, poids)` ou aucune. La zone est bornée ; dehors ne l'est
    /// pas (le cycle garde sa nuit).
    pub fn cible(&self, zone: Option<(f32, f32)>) -> f32 {
        let dehors = self.exterieur();
        let Some((ev, poids)) = zone else {
            return dehors;
        };
        let (min, max) = self.bornes();
        let dedans = fini(ev, min, max, dehors);
        let poids = fini(poids, 0.0, 1.0, 0.0);
        dehors + (dedans - dehors) * poids
    }

    /// Une étape de l'adaptation : de `courante` vers `cible` en `dt` secondes. Jamais au-delà de la cible.
    pub fn avancer(&self, courante: f32, cible: f32, dt: f32) -> f32 {
        if !courante.is_finite() {
            return cible;
        }
        let dt = fini(dt, 0.0, 1.0, 0.0);
        // ≈ 95 % du chemin en `transition_s` : e^(−3) ≈ 0,05.
        let tau = fini(
            self.transition_s,
            TRANSITION_MIN_S,
            TRANSITION_MAX_S,
            TRANSITION_DEFAUT_S,
        ) / 3.0;
        let part = 1.0 - ops::exp(-dt / tau);
        courante + (cible - courante) * part
    }
}

/// Zone gagnante pour un point du monde : `(ev100, poids)` de la zone de plus haute priorité qui compte (poids
/// > 0), à égalité celle de plus fort poids, puis la première. `zones` = (zone, transformation monde).
pub fn zone_gagnante<'a>(
    point: Vec3,
    zones: impl IntoIterator<Item = (&'a ZoneExposition, &'a GlobalTransform)>,
) -> Option<(f32, f32)> {
    let mut meilleure: Option<(i32, f32, f32)> = None;
    for (zone, global) in zones {
        let inverse = global.affine().inverse();
        let poids = zone.poids_local(inverse.transform_point3(point));
        if poids <= 0.0 {
            continue;
        }
        let meilleure_que =
            |(p, w, _): (i32, f32, f32)| zone.priorite > p || (zone.priorite == p && poids > w);
        if meilleure.is_none_or(meilleure_que) {
            meilleure = Some((zone.priorite, poids, zone.ev100));
        }
    }
    meilleure.map(|(_, poids, ev)| (ev, poids))
}

#[cfg(feature = "rendu")]
pub(crate) fn construire(app: &mut App) {
    use bevy::transform::TransformSystems;
    app.add_systems(
        PostUpdate,
        adapter_exposition
            .after(crate::cycle::rendu::MiseAJourCycle)
            .before(TransformSystems::Propagate),
    );
}

#[cfg(feature = "rendu")]
fn adapter_exposition(
    temps: Res<Time>,
    zones: Query<(&ZoneExposition, &GlobalTransform)>,
    mut cameras: Query<(
        &ExpositionAdaptative,
        Option<&mut EtatExposition>,
        &mut bevy::camera::Exposure,
        &GlobalTransform,
        Entity,
    )>,
    mut commandes: Commands,
) {
    let dt = temps.delta_secs();
    for (reglage, etat, mut exposition, global, entite) in &mut cameras {
        let cible = reglage.cible(zone_gagnante(global.translation(), zones.iter()));
        let precedente = etat.as_ref().and_then(|e| e.ev100);
        let ev100 = precedente.map_or(cible, |p| reglage.avancer(p, cible, dt));
        if exposition.ev100 != ev100 {
            exposition.ev100 = ev100;
        }
        let nouveau = EtatExposition {
            ev100: Some(ev100),
            cible,
        };
        match etat {
            Some(mut e) => {
                if *e != nouveau {
                    *e = nouveau;
                }
            }
            None => {
                commandes.entity(entite).insert(nouveau);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poids_dedans_dehors_et_fondu() {
        let z = ZoneExposition::new(Vec3::new(5.0, 3.0, 10.0), 9.5);
        assert_eq!(z.poids_local(Vec3::ZERO), 1.0);
        assert_eq!(
            z.poids_local(Vec3::new(5.0, 3.0, 10.0)),
            1.0,
            "sur le bord : dedans"
        );
        assert_eq!(
            z.poids_local(Vec3::new(7.5, 0.0, 0.0)),
            0.0,
            "au-delà du fondu de 2 m"
        );
        let milieu = z.poids_local(Vec3::new(6.0, 0.0, 0.0));
        assert!((milieu - 0.5).abs() < 1e-6, "{milieu}");
        // Décroissance monotone dans la bande.
        let mut avant = 1.0;
        for i in 0..=20 {
            let w = z.poids_local(Vec3::new(5.0 + i as f32 * 0.1, 0.0, 0.0));
            assert!(w <= avant + 1e-6 && (0.0..=1.0).contains(&w));
            avant = w;
        }
        // Sans fondu : marche nette. Entrée non finie : 0.
        let net = ZoneExposition {
            fondu_m: 0.0,
            ..z.clone()
        };
        assert_eq!(net.poids_local(Vec3::new(5.01, 0.0, 0.0)), 0.0);
        assert_eq!(z.poids_local(Vec3::NAN), 0.0);
    }

    #[test]
    fn cible_bornee_mais_pas_la_nuit_du_cycle() {
        let r = ExpositionAdaptative::default();
        assert_eq!(r.cible(None), 13.8);
        assert_eq!(r.cible(Some((9.5, 1.0))), 9.5);
        assert_eq!(r.cible(Some((2.0, 1.0))), 8.0, "zone bornée en bas");
        assert_eq!(r.cible(Some((19.0, 1.0))), 14.0, "zone bornée en haut");
        assert!((r.cible(Some((9.8, 0.5))) - 11.8).abs() < 1e-5);
        // La nuit du cycle (EV 4) n'est pas bornée ; une zone éclairée l'est.
        let nuit = ExpositionAdaptative {
            ev100_exterieur: 4.0,
            ..default()
        };
        assert_eq!(nuit.cible(None), 4.0);
        assert_eq!(nuit.cible(Some((9.0, 1.0))), 9.0);
        // Valeurs folles : finies, dans les bornes absolues.
        let fou = ExpositionAdaptative {
            ev100_exterieur: f32::NAN,
            ev100_min: f32::INFINITY,
            ev100_max: -100.0,
            transition_s: f32::NAN,
        };
        for zone in [None, Some((f32::NAN, f32::NAN)), Some((1e9, 2.0))] {
            let c = fou.cible(zone);
            assert!(c.is_finite() && (EV100_MIN..=EV100_MAX).contains(&c), "{c}");
        }
        assert!(fou.avancer(10.0, 12.0, 0.016).is_finite());
    }

    #[test]
    fn transition_de_1_5_s() {
        let r = ExpositionAdaptative::default();
        let mut ev = 13.8;
        let dt = 1.0 / 60.0;
        let mut t = 0.0;
        let mut a_95 = None;
        while t < 3.0 {
            ev = r.avancer(ev, 9.5, dt);
            t += dt;
            assert!(ev >= 9.5 - 1e-4, "jamais au-delà de la cible : {ev}");
            if a_95.is_none() && (13.8 - ev) >= 0.95 * (13.8 - 9.5) {
                a_95 = Some(t);
            }
        }
        let a_95 = a_95.expect("95 % atteint");
        assert!((1.4..=1.6).contains(&a_95), "95 % en {a_95} s");
        assert!((ev - 9.5).abs() < 0.02);
        // Indépendant de la cadence : 30 img/s ou 144 img/s donnent presque la même valeur à 0,5 s.
        let apres = |n: u32| {
            let mut e = 13.8;
            for _ in 0..n {
                e = r.avancer(e, 9.5, 0.5 / n as f32);
            }
            e
        };
        assert!((apres(15) - apres(72)).abs() < 1e-3);
        // Image très longue (chargement) : dt borné à 1 s, pas de saut au-delà de la cible.
        assert!(r.avancer(13.8, 9.5, 100.0) >= 9.5);
    }

    #[test]
    fn zone_gagnante_priorite_et_orientation() {
        let hall = ZoneExposition::new(Vec3::new(10.0, 4.0, 10.0), 11.0);
        let coffres = ZoneExposition {
            priorite: 1,
            ..ZoneExposition::new(Vec3::new(3.0, 2.0, 3.0), 9.0)
        };
        let g_hall = GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 75.0));
        let g_coffres = GlobalTransform::from_translation(Vec3::new(2.0, 0.0, 75.0));
        let zones = [(&hall, &g_hall), (&coffres, &g_coffres)];
        assert_eq!(zone_gagnante(Vec3::new(2.0, 0.0, 75.0), zones), Some((9.0, 1.0)));
        assert_eq!(
            zone_gagnante(Vec3::new(-8.0, 0.0, 75.0), zones),
            Some((11.0, 1.0))
        );
        assert_eq!(zone_gagnante(Vec3::new(0.0, 0.0, 0.0), zones), None);
        // Boîte tournée de 90° autour de Y : la longueur passe sur X.
        let long = ZoneExposition {
            fondu_m: 0.0,
            ..ZoneExposition::new(Vec3::new(1.0, 1.0, 8.0), 10.0)
        };
        let tourne = GlobalTransform::from(Transform::from_rotation(Quat::from_rotation_y(
            core::f32::consts::FRAC_PI_2,
        )));
        assert!(zone_gagnante(Vec3::new(7.0, 0.0, 0.0), [(&long, &tourne)]).is_some());
        assert!(zone_gagnante(Vec3::new(0.0, 0.0, 7.0), [(&long, &tourne)]).is_none());
    }

    #[cfg(feature = "rendu")]
    #[test]
    fn le_systeme_entre_dans_la_banque_en_douceur() {
        use bevy::camera::Exposure;
        use core::time::Duration;
        let mut app = App::new();
        app.init_resource::<Time>();
        construire_pour_test(&mut app);
        app.world_mut().spawn((
            ZoneExposition::new(Vec3::new(10.0, 4.0, 10.0), 9.5),
            GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 75.0)),
        ));
        let camera = app
            .world_mut()
            .spawn((ExpositionAdaptative::default(), GlobalTransform::default()))
            .id();
        let ev = |app: &App| app.world().get::<Exposure>(camera).expect("Exposure").ev100;
        app.update();
        assert_eq!(ev(&app), 13.8, "dehors : première image sans transition");
        // Entrée dans le hall : transition, pas de saut.
        *app.world_mut()
            .get_mut::<GlobalTransform>(camera)
            .expect("caméra") = GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 75.0));
        let mut precedente = ev(&app);
        // 3 s : la transition (95 % en 1,5 s) est finie à 1 % près.
        for _ in 0..60 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            app.update();
            let e = ev(&app);
            assert!(e <= precedente && precedente - e < 1.0, "{precedente} → {e}");
            precedente = e;
        }
        assert!((ev(&app) - 9.5).abs() < 0.05, "{}", ev(&app));
        let etat = app.world().get::<EtatExposition>(camera).expect("état");
        assert_eq!(etat.cible, 9.5);
    }

    #[cfg(feature = "rendu")]
    #[test]
    fn le_cycle_donne_le_dehors_sans_borne() {
        use crate::cycle::HeureDuMonde;
        use crate::cycle::rendu::ExpositionDuCycle;
        use bevy::camera::Exposure;
        let mut app = App::new();
        app.init_resource::<Time>();
        crate::cycle::rendu::construire(&mut app);
        construire(&mut app);
        app.insert_resource(HeureDuMonde { jour: 79, heure: 0.0 });
        let camera = app
            .world_mut()
            .spawn((
                ExpositionDuCycle,
                ExpositionAdaptative::default(),
                GlobalTransform::default(),
            ))
            .id();
        app.update();
        let ev = |app: &App| app.world().get::<Exposure>(camera).expect("Exposure").ev100;
        let exterieur = |app: &App| {
            app.world()
                .get::<ExpositionAdaptative>(camera)
                .expect("réglage")
                .ev100_exterieur
        };
        // Minuit : l'exposition du cycle (≈ 4) passe telle quelle, sous la borne des zones (8).
        assert!(exterieur(&app) < 8.0, "{}", exterieur(&app));
        assert_eq!(ev(&app), exterieur(&app));
        // Midi : au-dessus de la borne haute (14), toujours telle quelle dehors.
        app.world_mut().resource_mut::<HeureDuMonde>().heure = 12.0;
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(core::time::Duration::from_secs(1));
        app.update();
        assert!(exterieur(&app) > 14.5, "{}", exterieur(&app));
        assert_eq!(
            app.world().get::<EtatExposition>(camera).expect("état").cible,
            exterieur(&app)
        );
    }

    #[cfg(feature = "rendu")]
    fn construire_pour_test(app: &mut App) {
        app.add_systems(PostUpdate, adapter_exposition);
    }
}

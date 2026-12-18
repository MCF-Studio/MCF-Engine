//! Effets visuels des véhicules : fumée de burn, moteur chaud (fumée sous le capot et air qui tremble au-dessus),
//! poussière ou gerbe d'eau derrière les roues selon le sol et la vitesse.
//!
//! Partie pure (toujours compilée, testée) : modèle de température du moteur, débits d'émission, vitesse de
//! glissement au contact. Partie rendu (feature `rendu`) : [`McfVehiculeEffetsPlugin`], qui émet dans les particules
//! de `mcf_ambiance` et pose un [`ChaleurAir`](mcf_ambiance::particules::chaleur::ChaleurAir) au-dessus du capot.
//!
//! Le sol vu par les effets ([`SurfaceEffets`]) est donné par l'application ([`SolEffets`]) : `mcf_vehicule` ne
//! connaît pas la nature du sol (elle est dans `mcf_monde`, qui dépend de ce crate).

use bevy::math::ops;
use bevy::prelude::*;

use crate::Vehicule;

/// Température du moteur chaud au ralenti (°C) : point de départ et valeur de repos.
pub const TEMPERATURE_REPOS_C: f32 = 90.0;
/// Température maximale du modèle (°C).
pub const TEMPERATURE_MAX_C: f32 = 150.0;
/// Constante de temps de la chauffe (s).
pub const CHAUFFE_S: f32 = 12.0;
/// Constante de temps du refroidissement (s) : plus lente que la chauffe (l'air tremble encore après un burn).
pub const REFROIDISSEMENT_S: f32 = 40.0;
/// Air qui tremble au-dessus du capot : de rien à plein entre ces températures (°C).
pub const CHALEUR_C: [f32; 2] = [100.0, 120.0];
/// Fumée légère sous le capot : de rien à pleine entre ces températures (°C).
pub const FUMEE_CAPOT_C: [f32; 2] = [118.0, 135.0];
/// Vitesse sous laquelle les roues ne soulèvent ni poussière ni eau : 10 km/h (m/s).
pub const VITESSE_POUSSIERE_M_S: f32 = 10.0 / 3.6;

/// Pas de Hermite borné (0 sous `a`, 1 au-dessus de `b`) ; 0 pour une entrée non finie.
fn lisse(a: f32, b: f32, x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn borne(v: f32, min: f32, max: f32) -> f32 {
    if v.is_finite() { v.clamp(min, max) } else { min }
}

/// Température d'équilibre du moteur (°C) : monte au régime élevé (au-delà de la moitié du rupteur), plus sous
/// charge, plus encore sans le refroidissement de l'air de la route (burn à l'arrêt). `regime_rel` : régime / rupteur.
pub fn temperature_cible(regime_rel: f32, charge: f32, vitesse_m_s: f32) -> f32 {
    let haut_regime = lisse(0.5, 0.95, regime_rel);
    let charge = borne(charge, 0.0, 1.0);
    // L'air de la route refroidit : ×1,25 à l'arrêt, ×0,75 au-delà de 90 km/h.
    let air = 1.25 - 0.5 * lisse(5.0, 25.0, borne(vitesse_m_s.abs(), 0.0, 100.0));
    (TEMPERATURE_REPOS_C + 55.0 * haut_regime * (0.3 + 0.7 * charge) * air).min(TEMPERATURE_MAX_C)
}

/// Avance la température `t` (°C) vers `cible` pendant `dt` (s) : chauffe en [`CHAUFFE_S`], refroidit en
/// [`REFROIDISSEMENT_S`] (premier ordre exact, stable pour tout pas).
pub fn avancer_temperature(t: f32, cible: f32, dt: f32) -> f32 {
    let t = borne(t, -40.0, TEMPERATURE_MAX_C);
    let cible = borne(cible, -40.0, TEMPERATURE_MAX_C);
    if !(dt > 0.0 && dt.is_finite()) {
        return t;
    }
    let tau = if cible > t { CHAUFFE_S } else { REFROIDISSEMENT_S };
    cible + (t - cible) * ops::exp(-dt / tau)
}

/// Intensité de l'air qui tremble au-dessus du capot (0 à 1).
pub fn intensite_chaleur(t: f32) -> f32 {
    lisse(CHALEUR_C[0], CHALEUR_C[1], t)
}

/// Intensité de la fumée sous le capot (0 à 1).
pub fn intensite_fumee_capot(t: f32) -> f32 {
    lisse(FUMEE_CAPOT_C[0], FUMEE_CAPOT_C[1], t)
}

/// Sol sous une roue, vu par les effets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SurfaceEffets {
    /// Sol dur et sec (asphalte, béton, pavés) : ni poussière ni eau ; fumée blanche si le pneu patine.
    Dure,
    /// Sol qui poudroie (terre, sable, chemin, herbe sèche) : poussière de sa couleur (albédo linéaire) ;
    /// `quantite` de 0 à 1.
    Poussiere {
        /// Couleur de la poussière (albédo linéaire).
        couleur: [f32; 3],
        /// Quantité relative, de 0 à 1.
        quantite: f32,
    },
    /// Sol mouillé ou eau peu profonde : gerbe d'eau ; `quantite` de 0 à 1.
    Eau {
        /// Quantité relative, de 0 à 1.
        quantite: f32,
    },
}

/// Débit de fumée de burn d'une roue (particules/s) : pneu au-delà du pic qui glisse vite sur le sol
/// (`vitesse_glissement`, m/s). Rien sous 4 m/s de glissement : un pneu qui crisse en virage ne fume pas.
/// Seuils avant le 2026-12-15 : 2,5 à 12 m/s et 1,2 à 2,5 fois le pic ; retour d'Aroun : fumée trop sensible,
/// maintenant gros dérapage ou burn seulement (4 à 14 m/s, 1,6 à 3 fois le pic).
pub fn debit_burn(vitesse_glissement: f32, glissement: f32) -> f32 {
    120.0 * lisse(4.0, 14.0, vitesse_glissement) * lisse(1.6, 3.0, glissement)
}

/// Débit de poussière d'une roue (particules/s) : rien sous [`VITESSE_POUSSIERE_M_S`], nuage croissant avec la
/// vitesse jusqu'à ≈ 80 km/h ; une roue qui patine en soulève aussi à l'arrêt.
pub fn debit_poussiere(vitesse_m_s: f32, vitesse_glissement: f32, quantite: f32) -> f32 {
    borne(quantite, 0.0, 1.0)
        * (90.0 * lisse(VITESSE_POUSSIERE_M_S, 22.0, vitesse_m_s.abs())
            + 60.0 * lisse(1.0, 8.0, vitesse_glissement))
}

/// Débit de gerbe d'eau d'une roue (particules/s) : rien sous [`VITESSE_POUSSIERE_M_S`].
pub fn debit_eau(vitesse_m_s: f32, quantite: f32) -> f32 {
    borne(quantite, 0.0, 1.0) * 80.0 * lisse(VITESSE_POUSSIERE_M_S, 25.0, vitesse_m_s.abs())
}

/// Contact d'une roue au sol, vu par les effets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactRoue {
    /// Point de contact (monde, m).
    pub point: Vec3,
    /// Vitesse du point de la caisse au contact (monde, m/s).
    pub vitesse: Vec3,
    /// Vers l'avant de la roue (monde, unitaire, braquage compris).
    pub avant: Vec3,
    /// Vitesse de glissement du pneu sur le sol (m/s) : longitudinal (rotation − avance) et latéral.
    pub vitesse_glissement: f32,
    /// Glissement longitudinal signé (m/s) : positif quand la roue tourne plus vite que le sol (patinage).
    pub patinage: f32,
}

/// Contact de la roue `i`, `None` si elle est en l'air (ou n'existe pas).
pub fn contact_roue(v: &Vehicule, i: usize) -> Option<ContactRoue> {
    let r = v.roues.get(i)?;
    if !r.contact {
        return None;
    }
    let rayon = v.fiche.essieux.get(r.essieu).map_or(0.3, |e| e.rayon_roue_m);
    let haut = v.rotation * Vec3::Y;
    let point = v.origine() + v.rotation * v.centre_roue(i) - haut * rayon;
    let vitesse = v.vitesse + v.vitesse_angulaire.cross(point - v.centre);
    let avant = v.rotation * (Quat::from_rotation_y(-r.braquage) * Vec3::NEG_Z);
    let patinage = r.omega * rayon - vitesse.dot(avant);
    let lateral = vitesse.dot(avant.cross(haut));
    Some(ContactRoue {
        point,
        vitesse,
        avant,
        vitesse_glissement: ops::sqrt(patinage * patinage + lateral * lateral),
        patinage,
    })
}

#[cfg(feature = "rendu")]
pub use rendu::{EffetsVehicule, McfVehiculeEffetsPlugin, ReglagesEffetsVehicule, SolEffets};

#[cfg(feature = "rendu")]
mod rendu {
    use super::*;
    use crate::{Commandes, VehiculeSimule};
    use mcf_ambiance::particules::chaleur::ChaleurAir;
    use mcf_ambiance::particules::{
        EMISSION_MAX, IdPrereglage, McfParticulesPlugin, MiseAJourParticules, Prereglage, ReserveParticules,
    };

    /// Roues suivies au plus par véhicule (au-delà : pas d'effet pour les roues en plus).
    const ROUES_MAX: usize = 12;

    /// Sol vu par les effets en un point (x, z). Par défaut : sol dur et sec partout.
    #[derive(Resource)]
    pub struct SolEffets(pub Box<dyn Fn(f32, f32) -> SurfaceEffets + Send + Sync>);

    impl Default for SolEffets {
        fn default() -> Self {
            Self(Box::new(|_, _| SurfaceEffets::Dure))
        }
    }

    /// Effets affichés (comparaison avec / sans, niveaux de qualité).
    #[derive(Resource, Debug, Clone, Copy, PartialEq)]
    pub struct ReglagesEffetsVehicule {
        /// Fumée de burn et sous le capot.
        pub fumee: bool,
        /// Poussière et gerbes d'eau des roues.
        pub poussiere: bool,
        /// Air qui tremble au-dessus du capot.
        pub chaleur: bool,
    }

    impl Default for ReglagesEffetsVehicule {
        fn default() -> Self {
            Self {
                fumee: true,
                poussiere: true,
                chaleur: true,
            }
        }
    }

    /// État des effets d'un véhicule (posé automatiquement sur chaque [`VehiculeSimule`]).
    #[derive(Component, Debug, Clone)]
    pub struct EffetsVehicule {
        /// Température du moteur (°C).
        pub temperature_c: f32,
        /// Reste fractionnaire des émissions (fumée, sol) par roue.
        restes: [[f32; 2]; ROUES_MAX],
        reste_capot: f32,
    }

    impl Default for EffetsVehicule {
        fn default() -> Self {
            Self::a_temperature(TEMPERATURE_REPOS_C)
        }
    }

    impl EffetsVehicule {
        /// État de départ avec un moteur à `temperature_c` (°C, bornée au modèle).
        pub fn a_temperature(temperature_c: f32) -> Self {
            Self {
                temperature_c: borne(temperature_c, -40.0, TEMPERATURE_MAX_C),
                restes: [[0.0; 2]; ROUES_MAX],
                reste_capot: 0.0,
            }
        }
    }

    /// Préréglages des effets, enregistrés une fois.
    #[derive(Resource, Debug, Clone, Copy)]
    struct Prereglages {
        burn: IdPrereglage,
        capot: IdPrereglage,
        poussiere: IdPrereglage,
        eau: IdPrereglage,
    }

    /// Colonne d'air chaud d'un véhicule (enfant).
    #[derive(Component, Debug, Clone, Copy)]
    struct CapotChaud;

    /// Fumée, poussière, eau et air chaud des véhicules. Ajoute les particules de `mcf_ambiance` si besoin.
    pub struct McfVehiculeEffetsPlugin;

    impl Plugin for McfVehiculeEffetsPlugin {
        fn build(&self, app: &mut App) {
            if !app.is_plugin_added::<McfParticulesPlugin>() {
                app.add_plugins(McfParticulesPlugin);
            }
            app.init_resource::<SolEffets>()
                .init_resource::<ReglagesEffetsVehicule>()
                .add_systems(Startup, enregistrer)
                .add_systems(Update, (equiper, emettre).chain().before(MiseAJourParticules));
        }
    }

    fn enregistrer(mut commandes: Commands, mut reserve: ResMut<ReserveParticules>) {
        let mut id = |p: Prereglage| reserve.enregistrer(p);
        // Fumée de pneu : blanche, dense, qui reste en l'air et dérive avec le vent.
        let burn = id(Prereglage {
            vie_s: [3.5, 6.0],
            taille_m: [0.5, 3.4],
            opacite: [0.6, 0.0],
            apparition: 0.06,
            gravite: -0.03,
            trainee: 0.9,
            vent: 1.0,
            dispersion_m_s: 0.6,
            couleur: [0.82, 0.82, 0.82],
            ..default()
        });
        // Fumée légère sous le capot : fine, grise, qui monte.
        let capot = id(Prereglage {
            vie_s: [1.5, 2.5],
            taille_m: [0.15, 1.1],
            opacite: [0.28, 0.0],
            apparition: 0.15,
            gravite: -0.08,
            trainee: 1.5,
            vent: 1.0,
            dispersion_m_s: 0.15,
            couleur: [0.62, 0.62, 0.64],
            ..default()
        });
        // Poussière : couleur du sol (donnée à l'émission), retombe lentement.
        let poussiere = id(Prereglage {
            vie_s: [1.8, 3.0],
            taille_m: [0.4, 2.9],
            opacite: [0.5, 0.0],
            apparition: 0.1,
            gravite: 0.02,
            trainee: 1.6,
            vent: 1.0,
            dispersion_m_s: 0.8,
            couleur: [0.4, 0.32, 0.22],
            ..default()
        });
        // Gerbe d'eau : brève, retombe vite.
        let eau = id(Prereglage {
            vie_s: [0.5, 0.9],
            taille_m: [0.2, 1.3],
            opacite: [0.35, 0.0],
            apparition: 0.05,
            gravite: 0.6,
            trainee: 2.0,
            vent: 0.5,
            dispersion_m_s: 1.2,
            couleur: [0.72, 0.75, 0.78],
            ..default()
        });
        if let (Some(burn), Some(capot), Some(poussiere), Some(eau)) = (burn, capot, poussiere, eau) {
            commandes.insert_resource(Prereglages {
                burn,
                capot,
                poussiere,
                eau,
            });
        } else {
            warn!("Effets des véhicules : plus de place pour les préréglages de particules, effets coupés.");
        }
    }

    /// Hauteur du capot (part de la hauteur de la caisse) et position de la colonne d'air (part de la longueur
    /// depuis l'avant). Moteur supposé à l'avant.
    const CAPOT_HAUTEUR: f32 = 0.66;
    const CAPOT_AVANT: f32 = 0.2;

    /// Point au-dessus du capot (repère du véhicule).
    fn point_capot(dimensions: [f32; 3]) -> Vec3 {
        let [_, h, l] = dimensions;
        Vec3::new(0.0, CAPOT_HAUTEUR * h, -0.5 * l + CAPOT_AVANT * l)
    }

    fn equiper(
        mut commandes: Commands,
        nouveaux: Query<(Entity, &VehiculeSimule, Has<EffetsVehicule>), Added<VehiculeSimule>>,
    ) {
        for (e, v, deja) in &nouveaux {
            let d = v.0.fiche.dimensions_m;
            let hauteur = 0.6;
            let mut e = commandes.entity(e);
            // Un état posé par l'application (température de départ) est gardé.
            if !deja {
                e.insert(EffetsVehicule::default());
            }
            e.with_child((
                Name::new("Capot chaud"),
                CapotChaud,
                ChaleurAir {
                    intensite: 0.0,
                    largeur_m: 0.75 * d[0],
                    hauteur_m: hauteur,
                },
                // Le pied de la colonne est un peu sous la tôle (fondu), son centre au-dessus.
                Transform::from_translation(point_capot(d) + Vec3::Y * (0.5 * hauteur - 0.1)),
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emettre(
        temps: Res<Time>,
        reglages: Res<ReglagesEffetsVehicule>,
        sol: Res<SolEffets>,
        prereglages: Option<Res<Prereglages>>,
        mut reserve: ResMut<ReserveParticules>,
        mut vehicules: Query<(&VehiculeSimule, &Commandes, &mut EffetsVehicule, &Children)>,
        mut capots: Query<&mut ChaleurAir, With<CapotChaud>>,
    ) {
        let dt = temps.delta_secs();
        let Some(pr) = prereglages.map(|p| *p) else {
            return;
        };
        if !(dt > 0.0 && dt.is_finite()) {
            return;
        }
        for (v, commandes, mut effets, enfants) in &mut vehicules {
            let v = &v.0;
            let fiche = &v.fiche;
            let regime_rel = v.transmission.tr_min() / fiche.moteur.rupteur_tr_min.max(1.0);
            let vitesse = v.vitesse.length();
            let cible = temperature_cible(regime_rel, commandes.accelerateur, vitesse);
            effets.temperature_c = avancer_temperature(effets.temperature_c, cible, dt);
            let haut = v.rotation * Vec3::Y;

            // Air qui tremble au-dessus du capot.
            let chaleur = if reglages.chaleur {
                intensite_chaleur(effets.temperature_c)
            } else {
                0.0
            };
            for enfant in enfants.iter() {
                if let Ok(mut c) = capots.get_mut(enfant)
                    && (c.intensite - chaleur).abs() > 0.004
                {
                    c.intensite = chaleur;
                }
            }

            // Fumée légère sous le capot (s'échappe par l'avant et les côtés).
            if reglages.fumee {
                effets.reste_capot += 25.0 * intensite_fumee_capot(effets.temperature_c) * dt;
                let n = effets.reste_capot.floor();
                effets.reste_capot -= n;
                if n > 0.0 {
                    let p = v.origine() + v.rotation * point_capot(fiche.dimensions_m);
                    reserve.emettre(pr.capot, p, v.vitesse * 0.8 + haut * 0.4, 0.35, None, n as u32);
                }
            }

            // Roues.
            for i in 0..v.roues.len().min(ROUES_MAX) {
                let Some(c) = contact_roue(v, i) else {
                    effets.restes[i] = [0.0; 2];
                    continue;
                };
                let glissement = v.roues[i].glissement;
                let surface = (sol.0)(c.point.x, c.point.z);
                let pied = c.point + haut * 0.12;
                // Fumée de burn : sol dur seulement (sur la terre, un pneu qui patine soulève de la poussière).
                let burn =
                    if reglages.fumee && matches!(surface, SurfaceEffets::Dure | SurfaceEffets::Eau { .. }) {
                        debit_burn(c.vitesse_glissement, glissement)
                    } else {
                        0.0
                    };
                let reste = &mut effets.restes[i];
                reste[0] += burn * dt;
                let n = reste[0].floor().min(EMISSION_MAX as f32);
                reste[0] -= reste[0].floor();
                if n > 0.0 {
                    // La bande de roulement projette la gomme vers l'arrière de la roue.
                    let projection = -c.avant * c.patinage.clamp(-10.0, 10.0) * 0.12;
                    let vit = c.vitesse * 0.3 + projection + haut * 0.6;
                    reserve.emettre(pr.burn, pied, vit, 0.25, None, n as u32);
                }
                // Poussière ou eau.
                let (debit, id, couleur) = match surface {
                    SurfaceEffets::Poussiere { couleur, quantite } if reglages.poussiere => (
                        debit_poussiere(c.vitesse.length(), c.vitesse_glissement, quantite),
                        pr.poussiere,
                        Some(couleur),
                    ),
                    SurfaceEffets::Eau { quantite } if reglages.poussiere => {
                        (debit_eau(c.vitesse.length(), quantite), pr.eau, None)
                    }
                    _ => (0.0, pr.poussiere, None),
                };
                reste[1] += debit * dt;
                let n = reste[1].floor().min(EMISSION_MAX as f32);
                reste[1] -= reste[1].floor();
                if n > 0.0 {
                    let projection = -c.avant * c.patinage.clamp(-10.0, 10.0) * 0.1;
                    let vit = c.vitesse * 0.25 + projection + haut * 0.9;
                    reserve.emettre(id, pied, vit, 0.2, couleur, n as u32);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fiche::{BERLINE, Fiche};
    use std::sync::Arc;

    #[test]
    fn le_moteur_chauffe_au_burn_et_refroidit_au_repos() {
        // Burn à l'arrêt : rupteur, pied au plancher.
        let burn = temperature_cible(1.0, 1.0, 0.0);
        assert!(burn > FUMEE_CAPOT_C[1], "burn {burn}");
        // Ralenti : la température de repos.
        assert_eq!(temperature_cible(800.0 / 6500.0, 0.0, 0.0), TEMPERATURE_REPOS_C);
        // Voie rapide en 6e (≈ 0,45 du rupteur) : pas de surchauffe.
        assert!(temperature_cible(0.45, 0.5, 36.0) < CHALEUR_C[0]);
        let mut t = TEMPERATURE_REPOS_C;
        for _ in 0..(10 * 60) {
            t = avancer_temperature(t, burn, 1.0 / 60.0);
        }
        assert!(intensite_chaleur(t) > 0.8, "après 10 s de burn : {t} °C");
        // Juste après le burn : encore chaud 5 s plus tard, au ralenti.
        let mut apres = t;
        for _ in 0..(5 * 60) {
            apres = avancer_temperature(apres, TEMPERATURE_REPOS_C, 1.0 / 60.0);
        }
        assert!(intensite_chaleur(apres) > 0.4, "5 s après : {apres} °C");
        // Au repos longtemps : retour au ralenti, plus d'air qui tremble.
        for _ in 0..(300 * 60) {
            apres = avancer_temperature(apres, TEMPERATURE_REPOS_C, 1.0 / 60.0);
        }
        assert!(intensite_chaleur(apres) == 0.0 && intensite_fumee_capot(apres) == 0.0);
        assert!(avancer_temperature(f32::NAN, f32::NAN, f32::NAN).is_finite());
        assert!(temperature_cible(f32::NAN, f32::NAN, f32::NAN).is_finite());
    }

    #[test]
    fn debits_bornes_et_nuls_hors_conditions() {
        assert_eq!(debit_burn(0.0, 0.0), 0.0);
        assert_eq!(debit_burn(3.5, 5.0), 0.0, "crissement en virage : pas de fumée");
        assert_eq!(debit_burn(10.0, 1.5), 0.0, "juste au-delà du pic : pas de fumée");
        assert!((debit_burn(20.0, 5.0) - 120.0).abs() < 1e-3);
        assert_eq!(debit_poussiere(0.0, 0.0, 1.0), 0.0);
        assert_eq!(debit_poussiere(9.0 / 3.6, 0.0, 1.0), 0.0, "rien sous 10 km/h");
        let a30 = debit_poussiere(30.0 / 3.6, 0.0, 1.0);
        let a70 = debit_poussiere(70.0 / 3.6, 0.0, 1.0);
        assert!(a30 > 0.0 && a70 > 2.0 * a30, "30 km/h : {a30}, 70 km/h : {a70}");
        assert_eq!(debit_poussiere(30.0, 10.0, 0.0), 0.0);
        assert!(
            debit_poussiere(0.0, 10.0, 1.0) > 0.0,
            "patinage sur la terre à l'arrêt"
        );
        assert_eq!(debit_eau(2.0, 1.0), 0.0);
        assert!(debit_eau(20.0, 1.0) > 0.0);
        for f in [
            debit_burn(f32::NAN, f32::NAN),
            debit_poussiere(f32::NAN, f32::NAN, f32::NAN),
        ] {
            assert_eq!(f, 0.0);
        }
    }

    #[test]
    fn contact_et_patinage() {
        let fiche = Arc::new(Fiche::lire(BERLINE.as_bytes()).expect("berline"));
        let mut v = Vehicule::nouveau(fiche, Vec3::ZERO, Quat::IDENTITY);
        assert!(contact_roue(&v, 0).is_none(), "roues en l'air au départ");
        v.roues[0].contact = true;
        v.roues[0].omega = 30.0;
        let c = contact_roue(&v, 0).expect("au sol");
        assert!((c.patinage - 30.0 * 0.34).abs() < 1e-3, "patinage {}", c.patinage);
        assert!((c.vitesse_glissement - c.patinage).abs() < 1e-3);
        assert!(c.point.y < 0.5);
        assert!(contact_roue(&v, 99).is_none());
    }
}

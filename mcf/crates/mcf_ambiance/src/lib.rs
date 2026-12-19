//! Ambiance MCF (chantier E-9, `mcf/docs/ambiance.md`) : lumière, particules, feu, ville de nuit.
//!
//! Soleil bas, rayons et brume (étape 2 de C-2026-12-11-LUMIERE) : [`brume`].
//!
//! Cycle jour / nuit (étape 3) : heure du monde, soleil et lune, calcul pur sans rendu ([`cycle`], lot 3a) ;
//! lumière des astres, ombres et exposition qui suivent l'heure ([`cycle::lumiere`], [`cycle::rendu`], lot 3b) ;
//! étoiles, brume du matin, lampadaires et enseignes allumés la nuit ([`cycle::etoiles`], [`cycle::brume_matin`],
//! [`lumieres::AllumageDeNuit`], lot 3c). Réglages lus dans le fichier d'ambiance ([`fichier`]). Réglage Haut / Bas
//! de la brume volumétrique, à chaud ([`qualite::QualiteAmbiance`], lot 3e). Soleil vu par la caméra (disque
//! atténué, halo, voile de jour pour les rayons) : [`soleil`].
//!
//! Fenêtres de bâtiment allumées la nuit (C-2026-12-19-E10, ville de nuit) : [`fenetres`]. Lueur de la ville
//! au-dessus des quartiers éclairés (étape 2) : [`lueur`].
//!
//! Exposition adaptative bornée par volumes intérieurs (C-2026-12-18-E4) : [`exposition`].
//!
//! Rue mouillée (#188, étape A) : sondes de reflet posables ([`sondes`]).
//!
//! Étape A2 (provisoire) : particules maison ([`particules`]) et air chaud ([`particules::chaleur`]).
//!
//! Étape A1 : la lumière d'un feu qui vacille ([`LumiereVacillante`]), déterministe (même graine = même
//! vacillement sur toutes les machines, rejouable pour une mesure). Les particules, les flammes et la ville de
//! nuit viennent aux étapes A2 à A5.
//!
//! Règle du chantier : pas de matériau modifié à chaque image, pas d'allocation par image. Ici, seules l'intensité
//! et la couleur d'une lumière changent.

#[cfg(feature = "rendu")]
pub mod brume;
pub mod cycle;
pub mod exposition;
pub mod fenetres;
pub mod fichier;
pub mod lueur;
pub mod lumieres;
pub mod particules;
#[cfg(feature = "rendu")]
pub mod qualite;
pub mod soleil;
#[cfg(feature = "rendu")]
pub mod sondes;
pub mod zones;

use bevy::math::ops;
use bevy::prelude::*;

/// Amplitude maximale du vacillement (part de l'intensité de base) : au-delà, la lumière clignote au lieu de
/// vaciller.
pub const AMPLITUDE_MAX: f32 = 0.6;
/// Vitesse maximale (multiplie les fréquences propres du vacillement).
pub const VITESSE_MAX: f32 = 4.0;

/// Fréquences propres du vacillement (Hz) et leur poids. La plus lente domine (la flamme respire), les rapides
/// donnent le crépitement. Fréquences sans rapport simple : le motif ne se répète pas à l'œil. Somme des poids = 1.
const COMPOSANTES: [(f64, f32); 4] = [(0.73, 0.40), (1.91, 0.30), (4.37, 0.18), (11.3, 0.12)];

/// Lumière de feu qui vacille : intensité et couleur bruitées autour d'une valeur de base. À poser sur une entité
/// qui porte une [`PointLight`] ; [`McfAmbiancePlugin`] la fait vivre.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct LumiereVacillante {
    /// Intensité de base (lumens), celle d'une flamme moyenne.
    pub lumens: f32,
    /// Écart relatif maximal autour de la base (0 = lumière fixe), borné à [`AMPLITUDE_MAX`].
    pub amplitude: f32,
    /// Multiplicateur des fréquences (1 = feu de camp calme), borné à [`VITESSE_MAX`].
    pub vitesse: f32,
    /// Couleur au plus fort de la flamme.
    pub couleur_vive: Color,
    /// Couleur au plus faible (plus rouge : une flamme qui baisse refroidit).
    pub couleur_sombre: Color,
    /// Graine : deux feux de graines différentes ne vacillent pas ensemble.
    pub graine: u32,
}

impl Default for LumiereVacillante {
    /// Feu de camp : ≈ 8 000 lm, flamme orangée (≈ 1 900 K) qui descend vers le rouge.
    fn default() -> Self {
        Self {
            lumens: 8_000.0,
            amplitude: 0.25,
            vitesse: 1.0,
            couleur_vive: Color::srgb(1.0, 0.62, 0.28),
            couleur_sombre: Color::srgb(1.0, 0.42, 0.14),
            graine: 0,
        }
    }
}

/// Mélangeur 32 bits (splitmix) : graine → nombre pseudo-aléatoire stable sur toutes les plateformes.
pub(crate) fn melange(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Bruit de vacillement dans [−1, 1] à l'instant `t` (s) : somme de sinus de phases tirées de la graine.
/// Déterministe ; `t` non fini → 0.
pub fn bruit_vacillement(t: f64, vitesse: f32, graine: u32) -> f32 {
    if !t.is_finite() {
        return 0.0;
    }
    let vitesse = f64::from(if vitesse.is_finite() {
        vitesse.clamp(0.0, VITESSE_MAX)
    } else {
        1.0
    });
    let mut somme = 0.0_f32;
    for (i, (frequence, poids)) in COMPOSANTES.iter().enumerate() {
        let tirage = melange(u64::from(graine) << 8 | i as u64);
        let phase = (tirage >> 11) as f64 / (1u64 << 53) as f64 * core::f64::consts::TAU;
        // Angle réduit modulo 2π en f64 avant le passage en f32 : pas de perte de précision après des heures.
        let angle = (core::f64::consts::TAU * frequence * vitesse * t + phase) % core::f64::consts::TAU;
        somme += poids * ops::sin(angle as f32);
    }
    somme.clamp(-1.0, 1.0)
}

impl LumiereVacillante {
    /// Amplitude utilisée (bornée, non finie → 0).
    pub fn amplitude_bornee(&self) -> f32 {
        if self.amplitude.is_finite() {
            self.amplitude.clamp(0.0, AMPLITUDE_MAX)
        } else {
            0.0
        }
    }

    /// Intensité (lumens) et couleur à l'instant `t` (s). Intensité dans
    /// `[lumens × (1 − amplitude), lumens × (1 + amplitude)]`, jamais négative ni non finie.
    pub fn etat(&self, t: f64) -> (f32, Color) {
        let base = if self.lumens.is_finite() {
            self.lumens.max(0.0)
        } else {
            0.0
        };
        let a = self.amplitude_bornee();
        let b = bruit_vacillement(t, self.vitesse, self.graine);
        let intensite = base * (1.0 + a * b);
        // b = −1 → couleur sombre, b = +1 → couleur vive.
        let couleur = self.couleur_sombre.mix(&self.couleur_vive, 0.5 * (b + 1.0));
        (intensite, couleur)
    }
}

/// Fait vivre les [`LumiereVacillante`] (temps virtuel de Bevy : une pause fige le feu).
pub struct McfAmbiancePlugin;

impl Plugin for McfAmbiancePlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "rendu")]
        app.add_systems(Update, faire_vaciller);
        #[cfg(feature = "rendu")]
        lumieres::construire(app);
        #[cfg(feature = "rendu")]
        sondes::construire(app);
        #[cfg(feature = "rendu")]
        brume::construire(app);
        #[cfg(feature = "rendu")]
        cycle::rendu::construire(app);
        #[cfg(feature = "rendu")]
        exposition::construire(app);
        #[cfg(feature = "rendu")]
        cycle::etoiles::construire(app);
        #[cfg(feature = "rendu")]
        cycle::brume_matin::construire(app);
        #[cfg(feature = "rendu")]
        qualite::construire(app);
        #[cfg(feature = "rendu")]
        soleil::construire(app);
        #[cfg(feature = "rendu")]
        fenetres::construire(app);
        #[cfg(feature = "rendu")]
        lueur::construire(app);
        #[cfg(not(feature = "rendu"))]
        let _ = app;
    }
}

#[cfg(feature = "rendu")]
fn faire_vaciller(temps: Res<Time>, mut lumieres: Query<(&mut PointLight, &LumiereVacillante)>) {
    let t = temps.elapsed_secs_f64();
    for (mut lumiere, vacillante) in &mut lumieres {
        let (intensite, couleur) = vacillante.etat(t);
        lumiere.intensity = intensite;
        lumiere.color = couleur;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_bruit_reste_borne_et_fini() {
        for graine in [0, 1, 7, u32::MAX] {
            for i in 0..20_000 {
                let t = f64::from(i) * 0.013;
                let b = bruit_vacillement(t, 1.0, graine);
                assert!(
                    b.is_finite() && (-1.0..=1.0).contains(&b),
                    "t={t} graine={graine} b={b}"
                );
            }
        }
        // Après une journée entière : toujours borné (angle réduit en f64).
        let b = bruit_vacillement(86_400.123, 1.0, 3);
        assert!(b.is_finite() && (-1.0..=1.0).contains(&b));
    }

    #[test]
    fn le_bruit_est_deterministe_et_depend_de_la_graine() {
        let a: Vec<f32> = (0..100)
            .map(|i| bruit_vacillement(f64::from(i) * 0.1, 1.0, 5))
            .collect();
        let b: Vec<f32> = (0..100)
            .map(|i| bruit_vacillement(f64::from(i) * 0.1, 1.0, 5))
            .collect();
        let c: Vec<f32> = (0..100)
            .map(|i| bruit_vacillement(f64::from(i) * 0.1, 1.0, 6))
            .collect();
        assert_eq!(a, b, "même graine, même vacillement");
        assert_ne!(a, c, "graines différentes, vacillements différents");
    }

    #[test]
    fn le_bruit_varie_vraiment() {
        // Sur 10 s, le bruit doit couvrir une bonne part de [−1, 1] (sinon la flamme paraît fixe).
        let valeurs: Vec<f32> = (0..1000)
            .map(|i| bruit_vacillement(f64::from(i) * 0.01, 1.0, 2))
            .collect();
        let min = valeurs.iter().copied().fold(f32::INFINITY, f32::min);
        let max = valeurs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(max - min > 0.8, "écart {min} .. {max}");
    }

    #[test]
    fn entrees_non_finies_sans_danger() {
        assert_eq!(bruit_vacillement(f64::NAN, 1.0, 0), 0.0);
        assert_eq!(bruit_vacillement(f64::INFINITY, 1.0, 0), 0.0);
        assert!(bruit_vacillement(1.0, f32::NAN, 0).is_finite());
        let l = LumiereVacillante {
            lumens: f32::NAN,
            amplitude: f32::INFINITY,
            ..default()
        };
        let (i, _) = l.etat(1.0);
        assert_eq!(i, 0.0);
    }

    #[test]
    fn intensite_dans_ses_bornes() {
        let l = LumiereVacillante {
            amplitude: 5.0, // bornée à AMPLITUDE_MAX
            ..default()
        };
        assert_eq!(l.amplitude_bornee(), AMPLITUDE_MAX);
        for i in 0..5000 {
            let (intensite, _) = l.etat(f64::from(i) * 0.007);
            assert!(intensite >= l.lumens * (1.0 - AMPLITUDE_MAX) - 1e-3);
            assert!(intensite <= l.lumens * (1.0 + AMPLITUDE_MAX) + 1e-3);
        }
        // Amplitude nulle : lumière fixe.
        let fixe = LumiereVacillante {
            amplitude: 0.0,
            ..default()
        };
        assert_eq!(fixe.etat(3.3).0, fixe.lumens);
    }
}

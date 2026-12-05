//! Éclairs pendant les orages (étape 8, repris au chantier « ciel d'orage ») : en temps d'orage (forte pluie,
//! cumulonimbus, ciel couvert, pas de neige), des éclairs à intervalles aléatoires bornés, plus fréquents quand
//! l'orage est plus fort ([`Orage::intensite`], [`Orage::frequence`]). Chaque éclair est publié en message
//! [`Eclair`] : le son programme le tonnerre (délai = distance / 343 m/s), le rendu fait le flash
//! ([`Orage::eclat`], plusieurs coups de foudre dans le même canal) et parfois le trait de foudre (module
//! `eclairs`). Sans rendu : le serveur peut tirer les éclairs et les diffuser. Tout est déterministe à graine
//! donnée ([`Orage::avec_graine`]).

use bevy::math::ops;
use bevy::prelude::*;

use crate::bruit::hash;
use crate::etat::EtatMeteo;

/// Vitesse du son (m/s).
pub const VITESSE_SON: f32 = 343.0;
/// Coups de foudre au plus dans un même éclair.
pub const COUPS_MAX: usize = 4;
/// Intervalle minimal entre deux éclairs (s), même à fréquence maximale.
pub const INTERVALLE_MIN_S: f32 = 4.0;

/// Un éclair vient de frapper.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct Eclair {
    /// 0 = loin (3,5 km), 1 = tout près (250 m).
    pub proximite: f32,
    /// Distance horizontale depuis la caméra (m).
    pub distance_m: f32,
    /// Délai avant le tonnerre (s).
    pub delai_tonnerre_s: f32,
    /// Direction de l'éclair vue de la caméra, en degrés dans le plan XZ (0° = vers −Z, 90° = vers +X).
    pub azimut_deg: f32,
    /// Nombre de coups de foudre successifs dans le même canal (1 à [`COUPS_MAX`]).
    pub coups: u32,
    /// Foudre jusqu'au sol, trait visible ; sinon éclair dans les nuages (flash seul).
    pub au_sol: bool,
    /// Graine de la forme du trait.
    pub graine: u32,
}

impl Eclair {
    /// Éclair à une proximité donnée (un coup, dans les nuages, vers −Z).
    pub fn new(proximite: f32) -> Self {
        let p = if proximite.is_finite() {
            proximite.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let distance_m = 3500.0 + (250.0 - 3500.0) * p;
        Self {
            proximite: p,
            distance_m,
            delai_tonnerre_s: distance_m / VITESSE_SON,
            azimut_deg: 0.0,
            coups: 1,
            au_sol: false,
            graine: 0,
        }
    }

    /// Direction horizontale unitaire de l'éclair depuis la caméra.
    pub fn direction(&self) -> Vec3 {
        let a = self.azimut_deg.to_radians();
        Vec3::new(ops::sin(a), 0.0, -ops::cos(a))
    }
}

/// Tirage des éclairs.
#[derive(Resource, Reflect, Debug, Clone, PartialEq)]
#[reflect(Resource, Default)]
pub struct Orage {
    /// Autorise les éclairs.
    pub eclairs: bool,
    /// Multiplie la fréquence naturelle des éclairs (bornée à [0, 4] ; 0 = aucun éclair).
    pub frequence: f32,
    alea: u32,
    prochain: f32,
    depuis_eclair: f32,
    /// Début de chaque coup de foudre de l'éclair en cours (s après le premier), et leur nombre.
    debut_coups: [f32; COUPS_MAX],
    coups: u32,
}

impl Default for Orage {
    fn default() -> Self {
        Self::avec_graine(0x2545_f491)
    }
}

impl Orage {
    /// Orage dont les tirages (instants, distances, directions, formes) ne dépendent que de `graine` : deux
    /// machines avec la même graine et la même météo voient les mêmes éclairs.
    pub fn avec_graine(graine: u32) -> Self {
        Self {
            eclairs: true,
            frequence: 1.0,
            alea: hash(graine ^ 0x6a09_e667).max(1),
            prochain: 6.0,
            depuis_eclair: 100.0,
            debut_coups: [0.0; COUPS_MAX],
            coups: 0,
        }
    }

    /// Vrai si la météo est orageuse (mêmes seuils que SkyForge).
    pub fn orageux(etat: &EtatMeteo) -> bool {
        etat.precipitations > 0.55
            && etat.type_nuages > 0.6
            && etat.couverture_nuageuse > 0.7
            && etat.facteur_neige() < 0.5
    }

    /// Force de l'orage, 0 au seuil de [`Orage::orageux`] (ou hors orage), vers 1 pour une tempête complète.
    pub fn intensite(etat: &EtatMeteo) -> f32 {
        if !Self::orageux(etat) {
            return 0.0;
        }
        let pluie = (etat.precipitations - 0.55) / 0.45;
        let tours = (etat.type_nuages - 0.6) / 0.4;
        let couvert = (etat.couverture_nuageuse - 0.7) / 0.3;
        ((pluie + tours + couvert) / 3.0).clamp(0.0, 1.0)
    }

    /// Intervalle moyen entre deux éclairs (s) : 30 s au seuil de l'orage, 8 s pour une tempête complète, divisé
    /// par [`Orage::frequence`]. Infini si la fréquence est nulle.
    pub fn intervalle_moyen(&self, etat: &EtatMeteo) -> f32 {
        let f = if self.frequence.is_finite() {
            self.frequence.clamp(0.0, 4.0)
        } else {
            1.0
        };
        if f <= 0.0 {
            return f32::INFINITY;
        }
        ((30.0 - 22.0 * Self::intensite(etat)) / f).max(INTERVALLE_MIN_S)
    }

    fn aleatoire(&mut self) -> f32 {
        self.alea = hash(self.alea.wrapping_add(0x9e37_79b9));
        (self.alea & 0x00ff_ffff) as f32 / 16_777_216.0
    }

    /// Avance de `dt` secondes ; renvoie l'éclair s'il en tombe un.
    pub fn avancer(&mut self, etat: &EtatMeteo, dt: f32) -> Option<Eclair> {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.depuis_eclair = (self.depuis_eclair + dt).min(1000.0);
        let moyen = self.intervalle_moyen(etat);
        if !self.eclairs || !Self::orageux(etat) || dt <= 0.0 || !moyen.is_finite() {
            return None;
        }
        self.prochain -= dt;
        if self.prochain > 0.0 {
            return None;
        }
        // Plus d'éclairs lointains que proches.
        let u = self.aleatoire();
        let proximite = u * u;
        let azimut = self.aleatoire() * 360.0;
        // Un tiers environ touche le sol en vue (trait visible) ; les autres restent dans les nuages.
        let au_sol = self.aleatoire() < 0.4;
        let eclair = self.frapper(proximite, azimut, au_sol);
        self.prochain = (moyen * (0.35 + 1.3 * self.aleatoire())).max(INTERVALLE_MIN_S);
        Some(eclair)
    }

    /// Fait tomber un éclair tout de suite (démonstrations, scénario de jeu, essai), avec les tirages de l'orage
    /// pour les coups et la forme. Ne change pas l'instant du prochain éclair naturel.
    pub fn provoquer(&mut self, proximite: f32, azimut_deg: f32, au_sol: bool) -> Eclair {
        let azimut = if azimut_deg.is_finite() {
            azimut_deg.rem_euclid(360.0)
        } else {
            0.0
        };
        self.frapper(proximite, azimut, au_sol)
    }

    fn frapper(&mut self, proximite: f32, azimut_deg: f32, au_sol: bool) -> Eclair {
        let mut eclair = Eclair::new(proximite);
        eclair.azimut_deg = azimut_deg;
        eclair.au_sol = au_sol;
        // 1 à 4 coups, le plus souvent 1 ou 2, espacés de 50 à 130 ms (canal ionisé réutilisé).
        let v = self.aleatoire();
        eclair.coups = 1 + (v * v * COUPS_MAX as f32) as u32;
        eclair.coups = eclair.coups.min(COUPS_MAX as u32);
        let mut t = 0.0;
        for k in 0..COUPS_MAX {
            self.debut_coups[k] = t;
            t += 0.05 + 0.08 * self.aleatoire();
        }
        self.coups = eclair.coups;
        self.alea = hash(self.alea ^ 0x3c6e_f372);
        eclair.graine = self.alea;
        self.depuis_eclair = 0.0;
        eclair
    }

    /// Temps écoulé depuis le dernier éclair (s), borné à 1000 s.
    pub fn depuis_eclair(&self) -> f32 {
        self.depuis_eclair
    }

    /// Intensité du flash (0..1) : un pic par coup de foudre (le premier le plus fort), puis une courte lueur
    /// dans les nuages. Nulle au-delà de 1 s.
    pub fn eclat(&self) -> f32 {
        let s = self.depuis_eclair;
        if !(0.0..1.0).contains(&s) || self.coups == 0 {
            return 0.0;
        }
        let mut e: f32 = 0.0;
        for k in 0..(self.coups as usize).min(COUPS_MAX) {
            let d = s - self.debut_coups[k];
            if d >= 0.0 {
                let amplitude = 1.0 / (1.0 + 0.45 * k as f32);
                e = e.max(amplitude * ops::exp(-d * 22.0));
            }
        }
        let fin = self.debut_coups[(self.coups as usize - 1).min(COUPS_MAX - 1)];
        let lueur = if s >= fin {
            0.18 * ops::exp(-(s - fin) * 6.0)
        } else {
            0.18
        };
        // Coupure franche en fin de fenêtre (pas de résidu sous 1 %).
        let v = e.max(lueur);
        if v < 0.01 { 0.0 } else { v }
    }
}

pub(crate) fn avancer_orage(
    mut orage: ResMut<Orage>,
    etat: Res<EtatMeteo>,
    temps: Res<Time>,
    mut eclairs: MessageWriter<Eclair>,
) {
    if let Some(e) = orage.avancer(&etat, temps.delta_secs()) {
        eclairs.write(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::etat::PresetMeteo;

    #[test]
    fn deterministe_a_graine_donnee() {
        let etat = PresetMeteo::Tempete.etat();
        let tirer = |graine| {
            let mut o = Orage::avec_graine(graine);
            (0..3000)
                .filter_map(|_| o.avancer(&etat, 0.1))
                .map(|e| (e.distance_m, e.azimut_deg, e.coups, e.au_sol, e.graine))
                .collect::<Vec<_>>()
        };
        let a = tirer(7);
        assert!(!a.is_empty());
        assert_eq!(a, tirer(7));
        assert_ne!(a, tirer(8));
    }

    #[test]
    fn plus_frequent_dans_un_orage_plus_fort() {
        let fort = PresetMeteo::Tempete.etat();
        let mut faible = fort;
        faible.precipitations = 0.6;
        faible.type_nuages = 0.65;
        faible.couverture_nuageuse = 0.75;
        assert!(Orage::intensite(&fort) > 0.8);
        assert!(Orage::intensite(&faible) < 0.15);
        assert_eq!(Orage::intensite(&PresetMeteo::Pluie.etat()), 0.0);
        let compter = |etat: &EtatMeteo, frequence: f32| {
            let mut o = Orage::avec_graine(3);
            o.frequence = frequence;
            (0..36_000).filter(|_| o.avancer(etat, 0.1).is_some()).count()
        };
        // Une heure d'orage.
        let n_fort = compter(&fort, 1.0);
        let n_faible = compter(&faible, 1.0);
        assert!(n_fort > 2 * n_faible, "fort {n_fort}, faible {n_faible}");
        assert!(compter(&fort, 2.0) > n_fort * 3 / 2);
        assert_eq!(compter(&fort, 0.0), 0);
        // Borné : jamais plus d'un éclair toutes les INTERVALLE_MIN_S secondes.
        assert!(compter(&fort, 4.0) as f32 <= 3600.0 / INTERVALLE_MIN_S + 1.0);
    }

    #[test]
    fn coups_multiples_et_flash_borne() {
        let mut o = Orage::avec_graine(11);
        let mut vus = [false; COUPS_MAX + 1];
        for _ in 0..200 {
            let e = o.provoquer(0.5, 90.0, true);
            assert!((1..=COUPS_MAX as u32).contains(&e.coups));
            assert!((e.direction() - Vec3::X).length() < 1e-5);
            vus[e.coups as usize] = true;
            let mut pics = 0;
            let mut avant = 0.0;
            let mut monte = false;
            for i in 0..120 {
                let v = o.eclat();
                assert!((0.0..=1.0).contains(&v));
                if v > avant + 1e-4 {
                    monte = true;
                } else if monte && v < avant {
                    pics += 1;
                    monte = false;
                }
                avant = v;
                if i == 0 {
                    assert!(v > 0.99);
                }
                o.depuis_eclair += 1.0 / 120.0;
            }
            // Le premier pic est à t = 0 (pas de montée) : les autres coups font chacun un pic.
            assert!(
                pics + 1 >= e.coups as usize - 1,
                "{pics} pics pour {} coups",
                e.coups
            );
            o.depuis_eclair = 1.0;
            assert_eq!(o.eclat(), 0.0);
        }
        assert!(vus[1] && vus[2], "{vus:?}");
    }
}

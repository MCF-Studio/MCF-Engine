//! Moteur, embrayage, boîte et pont : comportement de chaque organe. Le couplage avec les roues (embrayage collé
//! ou qui patine) est résolu avec elles, de façon implicite, dans [`crate::physique`].
//!
//! - Moteur : couple à pleine charge interpolé sur la courbe de la fiche ; l'accélérateur dose entre ce couple et
//!   le couple de pertes (négatif) : **frein moteur** dès qu'on lève le pied, plus fort à haut régime, donc en
//!   rapport court. Régulation du ralenti, coupure au rupteur.
//! - Boîte : rapports de la fiche, point mort (0), marche arrière (−1). Passage : embrayage ouvert et gaz coupés
//!   pendant `passage_s`.
//! - Boîte **auto** (préférence du joueur) : montée et descente selon le régime et la charge, avec hystérésis ;
//!   marche arrière en restant sur le frein à l'arrêt. Boîte **manuelle** : le joueur monte et descend.
//! - Embrayage automatique : il colle selon le régime (démarrage en douceur, jamais de calage) ; sinon, la pédale.

use crate::fiche::{Boite, Moteur};
use serde::{Deserialize, Serialize};

/// tr/min → rad/s.
pub const TR_MIN: f32 = std::f32::consts::TAU / 60.0;

/// Temps (s) à l'arrêt, pied sur le frein (ou sur l'accélérateur en marche arrière), avant que la boîte auto
/// change de sens.
const ATTENTE_SENS_S: f32 = 0.35;
/// Vitesse (m/s) sous laquelle le véhicule est considéré à l'arrêt pour changer de sens.
const ARRET_M_S: f32 = 0.4;
/// Temps minimal (s) entre la fin d'un passage et la décision du suivant (boîte auto).
const DELAI_ENTRE_PASSAGES_S: f32 = 0.8;

/// Boîte choisie par le joueur.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModeBoite {
    /// Boîte automatique.
    #[default]
    Auto,
    /// Boîte manuelle : le joueur passe les rapports.
    Manuelle,
}

impl Moteur {
    /// Couple à pleine charge (N·m) au régime `tr_min`, interpolé linéairement, constant aux extrémités.
    pub fn couple_max(&self, tr_min: f32) -> f32 {
        let c = &self.couple;
        let Some(premier) = c.first() else { return 0.0 };
        if tr_min <= premier[0] {
            return premier[1];
        }
        for w in c.windows(2) {
            let ([r0, c0], [r1, c1]) = (w[0], w[1]);
            if tr_min <= r1 {
                return c0 + (c1 - c0) * (tr_min - r0) / (r1 - r0);
            }
        }
        c.last().map_or(0.0, |d| d[1])
    }

    /// Couple de pertes (N·m, positif) : frottements et pompage, le frein moteur.
    pub fn pertes(&self, tr_min: f32) -> f32 {
        self.pertes_n_m[0] + self.pertes_n_m[1] * tr_min.max(0.0) / 1000.0
    }

    /// Ouverture des gaz effective : celle du conducteur, relevée par la régulation du ralenti, coupée au rupteur.
    pub fn gaz(&self, tr_min: f32, accelerateur: f32) -> f32 {
        if tr_min >= self.rupteur_tr_min {
            return 0.0;
        }
        let ralenti = ((self.ralenti_tr_min - tr_min) / 150.0).clamp(0.0, 1.0) * 0.5;
        accelerateur.clamp(0.0, 1.0).max(ralenti)
    }

    /// Couple net à la sortie du moteur (N·m) : négatif pied levé (frein moteur).
    pub fn couple(&self, tr_min: f32, gaz: f32) -> f32 {
        let pertes = self.pertes(tr_min);
        gaz * (self.couple_max(tr_min) + pertes) - pertes
    }
}

/// État de la transmission d'un véhicule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transmission {
    /// Rapport engagé : −1 marche arrière, 0 point mort, 1.. rapports avant.
    pub rapport: i32,
    /// Rapport vers lequel on passe (égal à `rapport` hors passage).
    pub rapport_vise: i32,
    /// Temps restant du passage en cours (s).
    pub passage_s: f32,
    /// Vitesse du moteur (rad/s).
    pub omega_moteur: f32,
    /// Temps passé à l'arrêt avec l'intention de changer de sens (s).
    attente_sens: f32,
    /// Temps depuis la fin du dernier passage (s) : la boîte auto ne repasse pas aussitôt (pas de pompage).
    #[serde(default)]
    depuis_passage: f32,
}

impl Transmission {
    /// Transmission au ralenti, en 1re.
    pub fn nouvelle(moteur: &Moteur) -> Self {
        Self {
            rapport: 1,
            rapport_vise: 1,
            passage_s: 0.0,
            omega_moteur: moteur.ralenti_tr_min * TR_MIN,
            attente_sens: 0.0,
            depuis_passage: 0.0,
        }
    }

    /// Régime du moteur (tr/min).
    pub fn tr_min(&self) -> f32 {
        self.omega_moteur / TR_MIN
    }

    /// Vrai si l'état est possible pour `boite` : rapports entre −1 et le dernier, durées finies et positives,
    /// régime fini. Sert à valider un état reçu du réseau ([`crate::Vehicule::restaurer`]).
    pub fn est_valide(&self, boite: &Boite) -> bool {
        let n = i32::try_from(boite.rapports.len()).unwrap_or(i32::MAX);
        let rapports = (-1..=n).contains(&self.rapport) && (-1..=n).contains(&self.rapport_vise);
        let durees = [self.passage_s, self.attente_sens, self.depuis_passage]
            .iter()
            .all(|d| d.is_finite() && *d >= 0.0);
        rapports && durees && self.omega_moteur.is_finite()
    }

    /// Démultiplication totale, moteur → roues (signée : négative en marche arrière, 0 au point mort ou pendant
    /// un passage).
    pub fn demultiplication(&self, boite: &Boite) -> f32 {
        if self.passage_s > 0.0 {
            return 0.0;
        }
        rapport_total(boite, self.rapport)
    }

    /// Demande un rapport (boîte manuelle, ou décision de la boîte auto) : passage de `passage_s`.
    pub fn passer(&mut self, boite: &Boite, rapport: i32) {
        let rapport = rapport.clamp(-1, boite.rapports.len() as i32);
        if rapport != self.rapport_vise {
            self.rapport_vise = rapport;
            self.passage_s = boite.passage_s;
        }
    }

    /// Avance le passage en cours.
    pub fn avancer(&mut self, dt: f32) {
        if self.passage_s > 0.0 {
            self.passage_s = (self.passage_s - dt).max(0.0);
            if self.passage_s <= 0.0 {
                self.rapport = self.rapport_vise;
                self.depuis_passage = 0.0;
            }
        } else {
            self.depuis_passage += dt;
        }
    }

    /// Boîte auto : choisit le rapport selon la charge et le régime **imposé par les roues** (vitesse de l'arbre
    /// de sortie, comme une vraie boîte), et le sens selon l'intention du conducteur. `avant` et `arriere` sont
    /// les pédales d'intention (accélérateur, frein), `vitesse` la vitesse du véhicule vers l'avant (m/s, négative
    /// en marche arrière), `omega_roues` la vitesse moyenne des roues motrices pondérée par leur part de couple
    /// (rad/s).
    ///
    /// Le régime du moteur ne sert pas à décider : pendant un passage l'embrayage est ouvert et le moteur retombe
    /// vers le ralenti ; juger sur lui faisait rétrograder en cascade juste après une montée (5 → 3 → 1 à 67 km/h).
    #[allow(clippy::too_many_arguments)]
    pub fn piloter_auto(
        &mut self,
        moteur: &Moteur,
        boite: &Boite,
        avant: f32,
        arriere: f32,
        vitesse: f32,
        omega_roues: f32,
        dt: f32,
    ) {
        if self.passage_s > 0.0 {
            return;
        }
        // Sens : à l'arrêt, rester sur le frein passe la marche arrière ; sur l'accélérateur, la 1re.
        let veut_reculer = self.rapport >= 0 && arriere > 0.1 && avant < 0.05;
        let veut_avancer = self.rapport <= 0 && avant > 0.1 && arriere < 0.05;
        if (veut_reculer || veut_avancer) && vitesse.abs() < ARRET_M_S {
            self.attente_sens += dt;
            if self.attente_sens >= ATTENTE_SENS_S {
                self.attente_sens = 0.0;
                self.passer(boite, if veut_reculer { -1 } else { 1 });
            }
            return;
        }
        self.attente_sens = 0.0;
        if self.rapport < 1 {
            return;
        }
        // Après un passage, la boîte attend avant d'en décider un autre (le temps que le véhicule réponde).
        if self.depuis_passage < DELAI_ENTRE_PASSAGES_S {
            return;
        }
        let charge = avant.clamp(0.0, 1.0);
        // Régime que les roues imposent au moteur sur le rapport engagé (embrayage collé).
        let tr = omega_roues * rapport_total(boite, self.rapport) / TR_MIN;
        let rupteur = moteur.rupteur_tr_min;
        let monte = (rupteur * (0.45 + 0.47 * charge)).max(moteur.ralenti_tr_min * 2.2);
        let n = boite.rapports.len() as i32;
        let r = self.rapport;
        if r < n && tr > monte {
            self.passer(boite, r + 1);
        } else if r > 1 {
            let descend = rupteur * (0.25 + 0.2 * charge);
            let apres = tr * boite.rapports[(r - 2) as usize] / boite.rapports[(r - 1) as usize];
            if tr < descend && apres < monte * 0.85 {
                self.passer(boite, r - 1);
            }
        }
    }

    /// Part de l'embrayage engagée, [0, 1] : automatique (selon le régime : démarrage sans calage), sinon
    /// `1 − pédale`. Ouvert pendant un passage et au point mort.
    pub fn engagement(&self, moteur: &Moteur, auto: bool, pedale: f32) -> f32 {
        if self.passage_s > 0.0 || self.rapport == 0 {
            return 0.0;
        }
        if auto {
            let debut = moteur.ralenti_tr_min * 1.05;
            let t = ((self.tr_min() - debut) / (moteur.ralenti_tr_min * 0.9)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        } else {
            1.0 - pedale.clamp(0.0, 1.0)
        }
    }
}

/// Démultiplication totale d'un rapport (signée), 0 au point mort.
pub fn rapport_total(boite: &Boite, rapport: i32) -> f32 {
    match rapport {
        -1 => -boite.marche_arriere * boite.pont,
        r if r >= 1 => boite.rapports.get((r - 1) as usize).copied().unwrap_or(0.0) * boite.pont,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fiche::{BERLINE, Fiche};

    fn fiche() -> Fiche {
        Fiche::lire(BERLINE.as_bytes()).expect("fiche")
    }

    #[test]
    fn courbe_de_couple_interpolee() {
        let m = fiche().moteur;
        assert_eq!(m.couple_max(500.0), 170.0);
        assert!((m.couple_max(2750.0) - 250.0).abs() < 1e-3);
        assert!((m.couple_max(5500.0) - 202.5).abs() < 1e-3);
        assert_eq!(m.couple_max(9000.0), 150.0);
    }

    #[test]
    fn frein_moteur_plus_fort_a_haut_regime() {
        let m = fiche().moteur;
        let bas = m.couple(1500.0, 0.0);
        let haut = m.couple(5000.0, 0.0);
        assert!(
            bas < 0.0 && haut < bas,
            "frein moteur {bas} à 1500, {haut} à 5000"
        );
        assert!(
            (m.couple(3000.0, 1.0) - 250.0).abs() < 1e-3,
            "pleine charge = courbe"
        );
    }

    #[test]
    fn ralenti_tenu_et_rupteur_coupe() {
        let m = fiche().moteur;
        assert!(
            m.gaz(600.0, 0.0) > 0.2,
            "sous le ralenti, la régulation ouvre les gaz"
        );
        assert_eq!(m.gaz(1500.0, 0.0), 0.0);
        assert_eq!(m.gaz(6600.0, 1.0), 0.0, "coupure au rupteur");
    }

    /// Vitesse des roues (rad/s) qui impose `tr_min` au moteur sur le rapport `r`.
    fn roues(f: &Fiche, r: i32, tr_min: f32) -> f32 {
        tr_min * TR_MIN / rapport_total(&f.boite, r)
    }

    #[test]
    fn boite_auto_monte_et_ne_redescend_pas_aussitot() {
        let f = fiche();
        let mut t = Transmission::nouvelle(&f.moteur);
        t.depuis_passage = 10.0;
        t.piloter_auto(&f.moteur, &f.boite, 1.0, 0.0, 10.0, roues(&f, 1, 6200.0), 0.01);
        assert_eq!(t.rapport_vise, 2, "montée en 2e à pleine charge");
        t.avancer(1.0);
        assert_eq!(t.rapport, 2);
        t.avancer(1.0);
        // Même vitesse de roues après la montée : régime × 2,10 / 3,60, pas de redescente (hystérésis).
        let w = roues(&f, 1, 6200.0);
        t.piloter_auto(&f.moteur, &f.boite, 1.0, 0.0, 10.0, w, 0.01);
        assert_eq!(t.rapport_vise, 2, "pas de redescente aussitôt (hystérésis)");
        // Pied levé, roues lentes : descente.
        t.piloter_auto(&f.moteur, &f.boite, 0.0, 0.0, 4.0, roues(&f, 2, 1300.0), 0.01);
        assert_eq!(t.rapport_vise, 1);
    }

    #[test]
    fn boite_auto_ignore_le_moteur_qui_retombe_pendant_un_passage() {
        let f = fiche();
        let mut t = Transmission::nouvelle(&f.moteur);
        t.rapport = 4;
        t.rapport_vise = 4;
        t.depuis_passage = 10.0;
        // 80 km/h en 4e, pied à moitié : le moteur est retombé au ralenti (embrayage ouvert juste avant).
        t.omega_moteur = f.moteur.ralenti_tr_min * TR_MIN;
        let w = 80.0 / 3.6 / 0.34;
        t.piloter_auto(&f.moteur, &f.boite, 0.4, 0.0, 80.0 / 3.6, w, 0.01);
        assert_eq!(
            t.rapport_vise, 4,
            "pas de rétrogradage sur un régime moteur trompeur"
        );
        // Juste après un passage : aucune décision pendant le délai.
        t.passer(&f.boite, 5);
        t.avancer(1.0);
        t.piloter_auto(&f.moteur, &f.boite, 0.0, 0.0, 20.0, roues(&f, 5, 1000.0), 0.01);
        assert_eq!(t.rapport_vise, 5, "délai entre deux passages");
    }

    #[test]
    fn marche_arriere_en_restant_sur_le_frein_a_l_arret() {
        let f = fiche();
        let mut t = Transmission::nouvelle(&f.moteur);
        for _ in 0..50 {
            t.piloter_auto(&f.moteur, &f.boite, 0.0, 1.0, 0.0, 0.0, 0.01);
        }
        assert_eq!(t.rapport_vise, -1);
        t.avancer(1.0);
        assert!(t.demultiplication(&f.boite) < 0.0);
        for _ in 0..50 {
            t.piloter_auto(&f.moteur, &f.boite, 1.0, 0.0, 0.0, 0.0, 0.01);
        }
        assert_eq!(t.rapport_vise, 1);
    }

    #[test]
    fn embrayage_auto_ouvert_au_ralenti_ferme_en_charge() {
        let f = fiche();
        let mut t = Transmission::nouvelle(&f.moteur);
        assert_eq!(t.engagement(&f.moteur, true, 0.0), 0.0);
        t.omega_moteur = 2500.0 * TR_MIN;
        assert_eq!(t.engagement(&f.moteur, true, 0.0), 1.0);
        assert_eq!(t.engagement(&f.moteur, false, 1.0), 0.0, "pédale enfoncée");
        t.passer(&f.boite, 2);
        assert_eq!(
            t.engagement(&f.moteur, true, 0.0),
            0.0,
            "ouvert pendant le passage"
        );
    }
}

//! Feux d'un véhicule : état voulu par le conducteur (phares, clignotants, détresse) et feux automatiques (stop,
//! recul, position). Sans rendu : le serveur peut tenir cet état et le répliquer ; le clignotement se lit sur une
//! horloge commune (`temps_s`, le temps du serveur en réseau) pour que tous les clients clignotent ensemble.

use bevy::prelude::*;

use crate::{Commandes, VehiculeSimule};

/// Fréquence des clignotants (Hz ; réglementation : 1,5 ± 0,5).
pub const FREQUENCE_CLIGNOTANT_HZ: f32 = 1.5;

/// Phares.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phares {
    /// Éteints.
    #[default]
    Eteints,
    /// Feux de croisement (codes).
    Codes,
    /// Feux de route (pleins phares).
    Route,
}

impl Phares {
    /// Suivant dans le cycle éteints → codes → route → éteints.
    pub fn suivant(self) -> Self {
        match self {
            Self::Eteints => Self::Codes,
            Self::Codes => Self::Route,
            Self::Route => Self::Eteints,
        }
    }
}

/// Clignotants.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Clignotant {
    /// Aucun.
    #[default]
    Aucun,
    /// À gauche.
    Gauche,
    /// À droite.
    Droite,
    /// Feux de détresse (les deux côtés).
    Detresse,
}

/// Rôle d'un feu du modèle, lu à son nom (`mcf/docs/convention-vehicules.md`, section 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoleFeu {
    /// Clignotant (avant, arrière ou latéral).
    Clignotant {
        /// Côté gauche (sinon droit).
        gauche: bool,
    },
    /// Phare.
    Phare,
    /// Feu de position arrière.
    Position,
    /// Feu stop.
    Stop,
    /// Feu de recul.
    Recul,
}

impl RoleFeu {
    /// Rôle d'un nœud du modèle d'après son nom exact. Phares et feux arrière : suffixe `_G`, `_D` ou `_CENTRE`
    /// (feu unique, une moto par exemple) ; clignotants : `_G` ou `_D` seulement.
    pub fn du_nom(nom: &str) -> Option<Self> {
        let cote = |s: &str| match s {
            "G" => Some(true),
            "D" => Some(false),
            _ => None,
        };
        if let Some(reste) = nom.strip_prefix("CLIGNOTANT_") {
            let (place, c) = reste.split_once('_')?;
            if !matches!(place, "AV" | "AR" | "LAT") {
                return None;
            }
            return Some(Self::Clignotant { gauche: cote(c)? });
        }
        let (role, c) = if let Some(c) = nom.strip_prefix("PHARE_") {
            (Self::Phare, c)
        } else if let Some(c) = nom.strip_prefix("FEU_POSITION_AR_") {
            (Self::Position, c)
        } else if let Some(c) = nom.strip_prefix("FEU_STOP_") {
            (Self::Stop, c)
        } else {
            (Self::Recul, nom.strip_prefix("FEU_RECUL_")?)
        };
        (c == "CENTRE" || cote(c).is_some()).then_some(role)
    }

    /// Luminance du feu allumé (cd/m²), ordre de grandeur des feux réels. La couleur vient du modèle.
    pub fn luminance_cd_m2(self) -> f32 {
        match self {
            Self::Position => 3_000.0,
            Self::Stop => 25_000.0,
            Self::Clignotant { .. } => 25_000.0,
            Self::Recul => 15_000.0,
            Self::Phare => 60_000.0,
        }
    }
}

/// Feux d'un véhicule. Le conducteur règle `phares` et `clignotant` ; `stop` et `recul` suivent les commandes et
/// la boîte ([`mettre_a_jour_feux`]).
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct Feux {
    /// Phares.
    pub phares: Phares,
    /// Clignotants ou détresse.
    pub clignotant: Clignotant,
    /// Feux stop (frein appuyé).
    pub stop: bool,
    /// Feux de recul (marche arrière engagée).
    pub recul: bool,
    /// Le volant est parti du côté du clignotant : il s'annulera au retour au centre.
    pub virage_engage: bool,
}

/// Direction au-delà de laquelle un virage est engagé (commande, [−1, 1]).
const VIRAGE_ENGAGE: f32 = 0.35;
/// Direction sous laquelle le volant est revenu au centre.
const VOLANT_CENTRE: f32 = 0.1;

impl Feux {
    /// Allume ou éteint un clignotant (une deuxième demande du même côté l'annule).
    pub fn basculer_clignotant(&mut self, voulu: Clignotant) {
        self.clignotant = if self.clignotant == voulu {
            Clignotant::Aucun
        } else {
            voulu
        };
        self.virage_engage = false;
    }

    /// Feux automatiques et annulation du clignotant après le virage, d'après les commandes et le rapport engagé.
    pub fn suivre(&mut self, commandes: &Commandes, rapport: i32) {
        self.stop = commandes.frein > 0.05;
        self.recul = rapport < 0;
        let d = commandes.direction;
        let vers_cote = match self.clignotant {
            Clignotant::Gauche => -d,
            Clignotant::Droite => d,
            _ => return,
        };
        if vers_cote > VIRAGE_ENGAGE {
            self.virage_engage = true;
        } else if self.virage_engage && vers_cote < VOLANT_CENTRE {
            self.clignotant = Clignotant::Aucun;
            self.virage_engage = false;
        }
    }

    /// Le feu de ce rôle est-il allumé à l'instant `temps_s` (horloge commune) ?
    pub fn allume(&self, role: RoleFeu, temps_s: f32) -> bool {
        match role {
            RoleFeu::Clignotant { gauche } => {
                let actif = match self.clignotant {
                    Clignotant::Aucun => false,
                    Clignotant::Gauche => gauche,
                    Clignotant::Droite => !gauche,
                    Clignotant::Detresse => true,
                };
                actif && (temps_s * FREQUENCE_CLIGNOTANT_HZ).rem_euclid(1.0) < 0.5
            }
            RoleFeu::Phare | RoleFeu::Position => self.phares != Phares::Eteints,
            RoleFeu::Stop => self.stop,
            RoleFeu::Recul => self.recul,
        }
    }
}

/// Feux automatiques de chaque véhicule (après la simulation, `FixedUpdate`).
pub(crate) fn mettre_a_jour_feux(mut vehicules: Query<(&VehiculeSimule, &Commandes, &mut Feux)>) {
    for (v, commandes, mut feux) in &mut vehicules {
        let avant = *feux;
        let mut nouveau = avant;
        nouveau.suivre(commandes, v.0.transmission.rapport);
        if nouveau != avant {
            *feux = nouveau;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_des_feux() {
        assert_eq!(
            RoleFeu::du_nom("CLIGNOTANT_AV_G"),
            Some(RoleFeu::Clignotant { gauche: true })
        );
        assert_eq!(
            RoleFeu::du_nom("CLIGNOTANT_LAT_D"),
            Some(RoleFeu::Clignotant { gauche: false })
        );
        assert_eq!(RoleFeu::du_nom("CLIGNOTANT_XX_D"), None);
        assert_eq!(RoleFeu::du_nom("PHARE_G"), Some(RoleFeu::Phare));
        assert_eq!(RoleFeu::du_nom("FEU_POSITION_AR_D"), Some(RoleFeu::Position));
        assert_eq!(RoleFeu::du_nom("FEU_STOP_CENTRE"), Some(RoleFeu::Stop));
        assert_eq!(RoleFeu::du_nom("FEU_RECUL_G"), Some(RoleFeu::Recul));
        assert_eq!(RoleFeu::du_nom("FEU_RECUL_G.001"), None);
        assert_eq!(RoleFeu::du_nom("SOCK_LUMIERE_PHARE_G"), None);
        // Feux uniques (moto) : suffixe _CENTRE, sauf pour les clignotants (toujours par paire).
        assert_eq!(RoleFeu::du_nom("PHARE_CENTRE"), Some(RoleFeu::Phare));
        assert_eq!(RoleFeu::du_nom("FEU_POSITION_AR_CENTRE"), Some(RoleFeu::Position));
        assert_eq!(RoleFeu::du_nom("FEU_RECUL_CENTRE"), Some(RoleFeu::Recul));
        assert_eq!(RoleFeu::du_nom("CLIGNOTANT_AR_CENTRE"), None);
        assert_eq!(RoleFeu::du_nom("PHARE_CENTRE.001"), None);
        assert_eq!(RoleFeu::du_nom("PHARE_"), None);
    }

    #[test]
    fn clignotant_a_1_5_hz() {
        let mut f = Feux::default();
        f.basculer_clignotant(Clignotant::Gauche);
        let g = RoleFeu::Clignotant { gauche: true };
        let d = RoleFeu::Clignotant { gauche: false };
        assert!(f.allume(g, 0.1) && !f.allume(g, 0.4) && f.allume(g, 0.7));
        assert!(!f.allume(d, 0.1));
        f.basculer_clignotant(Clignotant::Gauche);
        assert!(!f.allume(g, 0.1));
        f.basculer_clignotant(Clignotant::Detresse);
        assert!(f.allume(g, 0.1) && f.allume(d, 0.1));
    }

    #[test]
    fn clignotant_annule_apres_virage() {
        let mut f = Feux::default();
        f.basculer_clignotant(Clignotant::Droite);
        let c = |direction| Commandes {
            direction,
            ..default()
        };
        // Un léger coup de volant ne l'annule pas.
        f.suivre(&c(0.2), 1);
        f.suivre(&c(0.0), 1);
        assert_eq!(f.clignotant, Clignotant::Droite);
        // Braquer à gauche (côté opposé) non plus.
        f.suivre(&c(-0.8), 1);
        f.suivre(&c(0.0), 1);
        assert_eq!(f.clignotant, Clignotant::Droite);
        // Virage à droite puis retour au centre : annulé.
        f.suivre(&c(0.7), 1);
        assert_eq!(f.clignotant, Clignotant::Droite);
        f.suivre(&c(0.05), 1);
        assert_eq!(f.clignotant, Clignotant::Aucun);
        // La détresse ne s'annule jamais.
        f.basculer_clignotant(Clignotant::Detresse);
        f.suivre(&c(1.0), 1);
        f.suivre(&c(0.0), 1);
        assert_eq!(f.clignotant, Clignotant::Detresse);
    }

    #[test]
    fn stop_recul_position() {
        let mut f = Feux::default();
        f.suivre(
            &Commandes {
                frein: 0.5,
                ..default()
            },
            -1,
        );
        assert!(f.allume(RoleFeu::Stop, 0.0) && f.allume(RoleFeu::Recul, 0.0));
        assert!(!f.allume(RoleFeu::Position, 0.0));
        f.phares = Phares::Codes;
        f.suivre(&Commandes::default(), 2);
        assert!(!f.allume(RoleFeu::Stop, 0.0) && !f.allume(RoleFeu::Recul, 0.0));
        assert!(f.allume(RoleFeu::Position, 0.0) && f.allume(RoleFeu::Phare, 0.0));
    }
}

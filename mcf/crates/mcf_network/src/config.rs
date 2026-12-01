//! Configuration réseau d'un projet et politique des rôles autorisés (spec v0.2, §1.1 et §15).
//!
//! - Le module est **désactivé par défaut** : aucun rôle réseau n'est autorisé.
//! - Activer le réseau n'autorise **pas** l'hébergement par un joueur : `autoriser_hote_joueur` est un
//!   choix séparé, explicite, par projet. Le code d'hébergement n'existe d'ailleurs que dans les builds
//!   compilés avec la feature `listen_host`.
//! - Profil « serveur dédié exclusif » : connexion à un serveur dédié possible, hébergement refusé.
//!   C'est le seul profil envisageable pour MCF RP ; il n'est appliqué automatiquement à aucun projet.

/// Rôle réseau qu'une application demande à prendre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Invité qui se connecte à un serveur (dédié ou hôte joueur).
    Client,
    /// Joueur qui héberge la partie sur son PC (listen server).
    HoteJoueur,
    /// Processus serveur headless.
    ServeurDedie,
}

/// Refus d'un rôle par la configuration du projet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ErreurConfig {
    /// Le module réseau n'est pas activé pour ce projet.
    #[error("module réseau désactivé pour ce projet")]
    ReseauDesactive,
    /// Le projet n'autorise pas l'hébergement par un joueur.
    #[error("hébergement par un joueur interdit pour ce projet")]
    HebergementInterdit,
    /// Le projet n'autorise pas de serveur dédié.
    #[error("serveur dédié non autorisé pour ce projet")]
    DedieInterdit,
    /// Fréquence de simulation hors bornes.
    #[error("fréquence de simulation invalide : {0} (attendu 1 à 240)")]
    TickInvalide(u32),
    /// Capacité hors bornes.
    #[error("nombre maximal de joueurs invalide : {0} (attendu 1 à 256)")]
    CapaciteInvalide(u16),
}

/// Configuration réseau d'un projet. `Default` = module désactivé.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigReseau {
    /// Module réseau activé.
    pub actif: bool,
    /// Hébergement par un joueur autorisé (opt-in explicite).
    pub autoriser_hote_joueur: bool,
    /// Serveur dédié autorisé.
    pub autoriser_dedie: bool,
    /// Découverte LAN (P2 ; refusée tant que l'hébergement par joueur est interdit).
    pub decouverte_lan: bool,
    /// Joueurs au maximum, hôte joueur compris.
    pub max_joueurs: u16,
    /// Ticks de simulation par seconde.
    pub tick_hz: u32,
}

impl Default for ConfigReseau {
    fn default() -> Self {
        Self {
            actif: false,
            autoriser_hote_joueur: false,
            autoriser_dedie: false,
            decouverte_lan: false,
            max_joueurs: 8,
            tick_hz: 30,
        }
    }
}

impl ConfigReseau {
    /// Profil « serveur dédié exclusif » (illustratif, jamais appliqué automatiquement).
    pub fn dedie_exclusif() -> Self {
        Self {
            actif: true,
            autoriser_dedie: true,
            ..Self::default()
        }
    }

    /// Profil « hébergement par un joueur » (opt-in d'un jeu coopératif, p. ex. Dead or Alive Paintball).
    pub fn hebergement_joueur() -> Self {
        Self {
            actif: true,
            autoriser_hote_joueur: true,
            autoriser_dedie: true,
            ..Self::default()
        }
    }

    /// Vérifie les bornes. La découverte LAN sans hébergement par joueur est ramenée à `false`
    /// (rien à annoncer) plutôt que refusée.
    pub fn valider(mut self) -> Result<Self, ErreurConfig> {
        if !(1..=240).contains(&self.tick_hz) {
            return Err(ErreurConfig::TickInvalide(self.tick_hz));
        }
        if !(1..=256).contains(&self.max_joueurs) {
            return Err(ErreurConfig::CapaciteInvalide(self.max_joueurs));
        }
        if !self.autoriser_hote_joueur {
            self.decouverte_lan = false;
        }
        Ok(self)
    }

    /// Le projet autorise-t-il ce rôle ?
    pub fn autoriser(&self, role: Role) -> Result<(), ErreurConfig> {
        if !self.actif {
            return Err(ErreurConfig::ReseauDesactive);
        }
        match role {
            Role::Client => Ok(()),
            Role::HoteJoueur if self.autoriser_hote_joueur => Ok(()),
            Role::HoteJoueur => Err(ErreurConfig::HebergementInterdit),
            Role::ServeurDedie if self.autoriser_dedie => Ok(()),
            Role::ServeurDedie => Err(ErreurConfig::DedieInterdit),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desactive_par_defaut() {
        let c = ConfigReseau::default();
        for role in [Role::Client, Role::HoteJoueur, Role::ServeurDedie] {
            assert_eq!(c.autoriser(role), Err(ErreurConfig::ReseauDesactive));
        }
        assert!(!c.autoriser_hote_joueur && !c.decouverte_lan);
    }

    #[test]
    fn dedie_exclusif_refuse_l_hebergement() {
        let c = ConfigReseau::dedie_exclusif();
        assert_eq!(
            c.autoriser(Role::HoteJoueur),
            Err(ErreurConfig::HebergementInterdit)
        );
        assert_eq!(c.autoriser(Role::Client), Ok(()));
        assert_eq!(c.autoriser(Role::ServeurDedie), Ok(()));
    }

    #[test]
    fn lan_sans_hebergement_desactivee() {
        let c = ConfigReseau {
            decouverte_lan: true,
            ..ConfigReseau::dedie_exclusif()
        };
        assert!(!c.valider().expect("valide").decouverte_lan);
    }

    #[test]
    fn bornes() {
        let c = ConfigReseau {
            tick_hz: 0,
            ..ConfigReseau::hebergement_joueur()
        };
        assert_eq!(c.valider(), Err(ErreurConfig::TickInvalide(0)));
        let c = ConfigReseau {
            max_joueurs: 0,
            ..ConfigReseau::hebergement_joueur()
        };
        assert_eq!(c.valider(), Err(ErreurConfig::CapaciteInvalide(0)));
    }
}

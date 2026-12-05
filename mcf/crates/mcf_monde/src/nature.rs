//! Nature du sol : ce que touchent un pneu ou un pied (adhérence, sons de pas et de roulement, traces).

use mcf_carte::peinture::Surface;

/// Nature du sol sous un point. Le code `u8` est **stable** (réseau, sauvegardes) : jamais réutilisé, de nouvelles
/// natures prennent un code nouveau. Liste convenue avec Remember This Life (`mcf/docs/mcf-monde.md`) ; `Dalles` et
/// `PierreQuai` (12, 13) ajoutées pour suivre les revêtements peints de `mcf_carte`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
#[repr(u8)]
pub enum NatureSol {
    /// Inconnue (hors carte).
    Inconnu = 0,
    /// Enrobé routier.
    Asphalte = 1,
    /// Béton.
    Beton = 2,
    /// Pavés.
    Paves = 3,
    /// Gravier.
    Gravier = 4,
    /// Terre battue.
    Terre = 5,
    /// Herbe (terrain nu : c'est le matériau affiché aujourd'hui partout hors revêtement).
    Herbe = 6,
    /// Sable.
    Sable = 7,
    /// Boue (météo, plus tard).
    Boue = 8,
    /// Bois (planchers, pontons : avec les bâtiments).
    Bois = 9,
    /// Métal (passerelles, tôles : avec les bâtiments).
    Metal = 10,
    /// Eau peu profonde (au plus [`crate::PROFONDEUR_PEU_PROFONDE_M`]).
    EauPeuProfonde = 11,
    /// Grandes dalles de pierre.
    Dalles = 12,
    /// Pierre de quai.
    PierreQuai = 13,
}

impl NatureSol {
    /// Toutes les natures, dans l'ordre des codes.
    pub const TOUTES: [NatureSol; 14] = [
        Self::Inconnu,
        Self::Asphalte,
        Self::Beton,
        Self::Paves,
        Self::Gravier,
        Self::Terre,
        Self::Herbe,
        Self::Sable,
        Self::Boue,
        Self::Bois,
        Self::Metal,
        Self::EauPeuProfonde,
        Self::Dalles,
        Self::PierreQuai,
    ];

    /// Code stable.
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Nature d'un code (`None` : code inconnu de cette version).
    pub fn depuis_code(code: u8) -> Option<Self> {
        Self::TOUTES.into_iter().find(|n| n.code() == code)
    }

    /// Clé texte stable (journaux, banques de sons).
    pub const fn cle(self) -> &'static str {
        match self {
            Self::Inconnu => "inconnu",
            Self::Asphalte => "asphalte",
            Self::Beton => "beton",
            Self::Paves => "paves",
            Self::Gravier => "gravier",
            Self::Terre => "terre",
            Self::Herbe => "herbe",
            Self::Sable => "sable",
            Self::Boue => "boue",
            Self::Bois => "bois",
            Self::Metal => "metal",
            Self::EauPeuProfonde => "eau_peu_profonde",
            Self::Dalles => "dalles",
            Self::PierreQuai => "pierre_quai",
        }
    }

    /// Nature d'un revêtement peint de `mcf_carte`.
    pub const fn depuis_surface(s: Surface) -> Self {
        match s {
            Surface::Bitume => Self::Asphalte,
            Surface::Gravier => Self::Gravier,
            Surface::Dalles => Self::Dalles,
            Surface::Paves => Self::Paves,
            Surface::Beton => Self::Beton,
            Surface::Terre => Self::Terre,
            Surface::Sable => Self::Sable,
            Surface::Quai => Self::PierreQuai,
        }
    }

    /// Revêtement peint correspondant, s'il existe.
    pub const fn surface(self) -> Option<Surface> {
        match self {
            Self::Asphalte => Some(Surface::Bitume),
            Self::Gravier => Some(Surface::Gravier),
            Self::Dalles => Some(Surface::Dalles),
            Self::Paves => Some(Surface::Paves),
            Self::Beton => Some(Surface::Beton),
            Self::Terre => Some(Surface::Terre),
            Self::Sable => Some(Surface::Sable),
            Self::PierreQuai => Some(Surface::Quai),
            _ => None,
        }
    }

    /// Adhérence relative d'un pneu (1 = bitume sec, référence des fiches de véhicules) selon le mouillage (0 = sec,
    /// 1 = détrempé). Revêtements peints : valeurs de [`Surface::adherence_a`]. Autres natures : ordres de grandeur
    /// usuels (herbe sèche 0,5 à 0,6, mouillée 0,3 à 0,4), à affiner aux essais.
    pub fn adherence_a(self, mouillage: f32) -> f32 {
        if let Some(s) = self.surface() {
            return s.adherence_a(mouillage);
        }
        let m = if mouillage.is_finite() {
            mouillage.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (sec, mouille) = match self {
            Self::Herbe => (0.55, 0.35),
            Self::Boue => (0.35, 0.25),
            Self::Bois => (0.7, 0.45),
            Self::Metal => (0.6, 0.35),
            Self::EauPeuProfonde => (0.5, 0.5),
            _ => (1.0, 0.7),
        };
        sec + (mouille - sec) * m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_stables_et_uniques() {
        // Les codes convenus ne bougent jamais (réseau, sauvegardes du jeu).
        let attendus = [
            (NatureSol::Inconnu, 0),
            (NatureSol::Asphalte, 1),
            (NatureSol::Beton, 2),
            (NatureSol::Paves, 3),
            (NatureSol::Gravier, 4),
            (NatureSol::Terre, 5),
            (NatureSol::Herbe, 6),
            (NatureSol::Sable, 7),
            (NatureSol::Boue, 8),
            (NatureSol::Bois, 9),
            (NatureSol::Metal, 10),
            (NatureSol::EauPeuProfonde, 11),
            (NatureSol::Dalles, 12),
            (NatureSol::PierreQuai, 13),
        ];
        for (n, c) in attendus {
            assert_eq!(n.code(), c);
            assert_eq!(NatureSol::depuis_code(c), Some(n));
        }
        assert_eq!(NatureSol::depuis_code(200), None);
        let mut cles: Vec<_> = NatureSol::TOUTES.iter().map(|n| n.cle()).collect();
        cles.sort_unstable();
        cles.dedup();
        assert_eq!(cles.len(), NatureSol::TOUTES.len());
    }

    #[test]
    fn revetements_aller_retour() {
        for s in Surface::TOUTES {
            let n = NatureSol::depuis_surface(s);
            assert_eq!(n.surface(), Some(s));
            assert_eq!(n.adherence_a(0.3), s.adherence_a(0.3));
        }
        assert!(NatureSol::Herbe.adherence_a(1.0) < NatureSol::Herbe.adherence_a(0.0));
        assert_eq!(NatureSol::Herbe.adherence_a(f32::NAN), 0.55);
    }
}

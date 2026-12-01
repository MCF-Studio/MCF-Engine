//! Polices de l'éditeur (egui), embarquées dans le binaire.
//!
//! egui fournit par défaut la police Ubuntu (licence Ubuntu Font, hors de notre liste `cargo deny`) : ses polices par
//! défaut sont désactivées (`bevy_egui` sans `default_fonts`) et remplacées par des polices dont la licence est
//! connue et rangée à côté du fichier, dans `assets/polices/` :
//! - texte : Mona Sans (GitHub, OFL-1.1) ;
//! - code et chiffres alignés : Fira Mono (Mozilla, OFL-1.1) ;
//! - icônes de l'interface (✖ ⟳ 🔍 📦 ⚠…) : Noto Emoji (Google, OFL-1.1) et emoji-icon-font (MIT), les mêmes
//!   qu'egui, avec ses réglages de taille.
//!
//! Sans polices, egui ne peut rien écrire : elles sont posées par un observateur dès la création d'un contexte egui,
//! avant sa première passe.

use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::EguiContext;
use bevy_egui::egui::{FontData, FontDefinitions, FontFamily, FontTweak};

const TEXTE: &[u8] = include_bytes!("../assets/polices/MonaSans-VariableFont.ttf");
const CODE: &[u8] = include_bytes!("../assets/polices/FiraMono-Medium.ttf");
const EMOJI: &[u8] = include_bytes!("../assets/polices/NotoEmoji-Regular.ttf");
const ICONES: &[u8] = include_bytes!("../assets/polices/emoji-icon-font.ttf");

pub struct PolicesPlugin;

impl Plugin for PolicesPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(poser_polices);
    }
}

fn poser_polices(ajout: On<Add<EguiContext>>, mut contextes: Query<&mut EguiContext>) {
    if let Ok(mut contexte) = contextes.get_mut(ajout.entity) {
        contexte.get_mut().set_fonts(definitions());
    }
}

/// Jeu de polices de l'éditeur (public pour les tests).
pub fn definitions() -> FontDefinitions {
    let mut d = FontDefinitions::empty();
    let mut ajouter = |nom: &str, donnees: &'static [u8], echelle: f32| {
        let police = FontData::from_static(donnees).tweak(FontTweak {
            scale: echelle,
            ..default()
        });
        d.font_data.insert(nom.to_owned(), Arc::new(police));
    };
    ajouter("MonaSans", TEXTE, 1.0);
    ajouter("FiraMono", CODE, 1.0);
    ajouter("NotoEmoji", EMOJI, 0.81);
    ajouter("emoji-icon-font", ICONES, 0.90);
    let secours = ["NotoEmoji", "emoji-icon-font"];
    for (famille, principale) in [
        (FontFamily::Proportional, "MonaSans"),
        (FontFamily::Monospace, "FiraMono"),
    ] {
        let liste = std::iter::once(principale)
            .chain(secours)
            .map(str::to_owned)
            .collect();
        d.families.insert(famille, liste);
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn familles_completes() {
        let d = definitions();
        for famille in [FontFamily::Proportional, FontFamily::Monospace] {
            let noms = &d.families[&famille];
            assert!(noms.len() >= 3);
            assert!(
                noms.iter().all(|n| d.font_data.contains_key(n)),
                "{famille:?} : police absente"
            );
        }
    }

    /// egui lit les fichiers et écrit le texte avec Mona Sans. Les icônes (Noto Emoji, emoji-icon-font) ne sont pas
    /// testables ici : `has_glyph` d'egui 0.36 répond « absent » pour tout caractère servi par la police du glyphe de
    /// remplacement (TODO dans epaint `font.rs`). Couverture vérifiée avec fontTools le 2026-12-01 : tous les
    /// symboles de l'éditeur sont présents sauf ⛰ 🪄 🪑, déjà absents des polices d'origine d'egui.
    #[test]
    fn polices_lues() {
        let ctx = bevy_egui::egui::Context::default();
        ctx.set_fonts(definitions());
        ctx.begin_pass(Default::default());
        ctx.fonts_mut(|f| {
            for c in ['A', 'é', 'ç', '€', '«'] {
                assert!(
                    f.has_glyph(&bevy_egui::egui::FontId::proportional(14.0), c),
                    "glyphe absent : {c}"
                );
            }
            assert!(f.has_glyph(&bevy_egui::egui::FontId::monospace(14.0), '0'));
        });
    }
}

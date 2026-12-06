//! Polices de l'éditeur (egui), embarquées dans le binaire.
//!
//! egui fournit par défaut la police Ubuntu (licence Ubuntu Font, hors de notre liste `cargo deny`) : ses polices par
//! défaut sont désactivées (`bevy_egui` sans `default_fonts`) et remplacées par des polices dont la licence est
//! connue et rangée à côté du fichier, dans `assets/polices/` :
//! - texte : Mona Sans (GitHub, OFL-1.1), police variable : la famille [`TITRE`] la lit en demi-gras (axe `wght`) ;
//! - code et chiffres alignés : Fira Mono (Mozilla, OFL-1.1) ;
//! - icônes de l'interface : Lucide (ISC, `lucide-ISC.txt` ; même jeu que les icônes du prototype 2D), constantes
//!   dans [`crate::icones`] ; emoji de secours (✖ ⟳ 🔍 📦 ⚠…) : Noto Emoji (Google, OFL-1.1) et emoji-icon-font
//!   (MIT), les mêmes qu'egui, avec ses réglages de taille.
//!
//! Sans polices, egui ne peut rien écrire : elles sont posées par un observateur dès la création d'un contexte egui,
//! avant sa première passe.

use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::EguiContext;
use bevy_egui::egui::epaint::text::VariationCoords;
use bevy_egui::egui::{FontData, FontDefinitions, FontFamily, FontTweak};

const TEXTE: &[u8] = include_bytes!("../assets/polices/MonaSans-VariableFont.ttf");
const CODE: &[u8] = include_bytes!("../assets/polices/FiraMono-Medium.ttf");
const EMOJI: &[u8] = include_bytes!("../assets/polices/NotoEmoji-Regular.ttf");
const ICONES: &[u8] = include_bytes!("../assets/polices/emoji-icon-font.ttf");
/// Lucide 1.88.0 (`lucide-static`, police `font/lucide.ttf`), SHA-256 a4b25cfe…71c26.
const LUCIDE: &[u8] = include_bytes!("../assets/polices/lucide.ttf");

/// Famille des titres (panneaux, sections, onglets) : Mona Sans en demi-gras.
pub const TITRE: &str = "titre";

/// Graisse du texte courant et des titres (axe `wght` de Mona Sans, 200 à 900).
const GRAISSE_TEXTE: f32 = 420.0;
const GRAISSE_TITRE: f32 = 620.0;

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
    let mut ajouter = |nom: &str, donnees: &'static [u8], echelle: f32, graisse: Option<f32>| {
        let police = FontData::from_static(donnees).tweak(FontTweak {
            scale: echelle,
            // Les glyphes de Lucide vont de la ligne de base à 1 em : descendus pour être centrés sur le texte.
            y_offset_factor: if nom == "lucide" { 0.14 } else { 0.0 },
            coords: graisse.map_or_else(VariationCoords::default, |g| VariationCoords::new([(b"wght", g)])),
            ..default()
        });
        d.font_data.insert(nom.to_owned(), Arc::new(police));
    };
    ajouter("MonaSans", TEXTE, 1.0, Some(GRAISSE_TEXTE));
    ajouter("MonaSansTitre", TEXTE, 1.0, Some(GRAISSE_TITRE));
    ajouter("FiraMono", CODE, 1.0, None);
    ajouter("NotoEmoji", EMOJI, 0.81, None);
    ajouter("emoji-icon-font", ICONES, 0.90, None);
    ajouter("lucide", LUCIDE, 0.92, None);
    let secours = ["lucide", "NotoEmoji", "emoji-icon-font"];
    for (famille, principale) in [
        (FontFamily::Proportional, "MonaSans"),
        (FontFamily::Name(TITRE.into()), "MonaSansTitre"),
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
        for famille in [
            FontFamily::Proportional,
            FontFamily::Name(TITRE.into()),
            FontFamily::Monospace,
        ] {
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

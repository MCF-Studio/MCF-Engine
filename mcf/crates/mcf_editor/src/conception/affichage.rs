//! Options locales de portée d'affichage, indépendantes du contenu de la carte.

use bevy::prelude::*;
use bevy_egui::egui;

#[derive(Resource, Clone)]
pub struct Affichage {
    pub distance_m: f32,
    pub detail_m: f32,
    pub routes_m: f32,
    pub vie_marine: bool,
    /// Discord Rich Presence (E6 point 6) : activé par défaut, demande d'Aroun.
    pub discord: bool,
    pub ouvert: bool,
    message: String,
}

impl Default for Affichage {
    fn default() -> Self {
        Self {
            distance_m: 40_000.0,
            detail_m: 1000.0,
            routes_m: 2000.0,
            vie_marine: true,
            discord: true,
            ouvert: false,
            message: String::new(),
        }
    }
}

impl Affichage {
    fn chemin() -> Option<std::path::PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|p| {
            std::path::PathBuf::from(p)
                .join("MCF-Engine")
                .join("affichage.txt")
        })
    }

    fn lire(texte: &str) -> Option<Self> {
        let v: Vec<f32> = texte
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        if !(3..=5).contains(&v.len()) || !v.iter().all(|v| v.is_finite()) {
            return None;
        }
        Some(Self {
            distance_m: v[0].clamp(300.0, 40_000.0),
            detail_m: v[1].clamp(100.0, 1500.0),
            routes_m: v[2].clamp(100.0, 8000.0),
            vie_marine: v.get(3).is_none_or(|v| *v >= 0.5),
            discord: v.get(4).is_none_or(|v| *v >= 0.5),
            ..default()
        })
    }

    pub fn charger() -> Self {
        use std::io::Read;
        // Lecture bornée : un fichier de plus de 128 octets est refusé sans être lu en entier.
        Self::chemin()
            .and_then(|p| std::fs::File::open(p).ok())
            .and_then(|f| {
                let mut s = String::new();
                f.take(129).read_to_string(&mut s).ok()?;
                (s.len() <= 128).then_some(s)
            })
            .and_then(|s| Self::lire(&s))
            .unwrap_or_default()
    }

    /// Écriture atomique : fichier temporaire voisin, puis renommage (jamais de fichier à moitié écrit).
    fn enregistrer(&self) -> Result<(), String> {
        let p = Self::chemin().ok_or("Dossier des options indisponible")?;
        let dossier = p.parent().ok_or("Dossier des options indisponible")?;
        std::fs::create_dir_all(dossier).map_err(|e| e.to_string())?;
        let temporaire = p.with_extension("txt.tmp");
        let texte = format!(
            "{} {} {} {} {}\n",
            self.distance_m,
            self.detail_m,
            self.routes_m,
            u8::from(self.vie_marine),
            u8::from(self.discord)
        );
        std::fs::write(&temporaire, texte).map_err(|e| e.to_string())?;
        std::fs::rename(&temporaire, &p).map_err(|e| e.to_string())
    }

    pub fn panneau(&mut self, ctx: &egui::Context, calques: &mut super::calques::Calques) {
        if !self.ouvert {
            return;
        }
        let mut ouvert = self.ouvert;
        egui::Window::new("Options d’affichage").open(&mut ouvert).resizable(false).show(ctx, |ui| {
            ui.label("Portées depuis la caméra 3D, en mètres. Le Plan reste complet.");
            crate::theme::curseur(ui, "Affichage 3D", &mut self.distance_m, 300.0..=40_000.0, "m", true)
                .on_hover_text("Distance d’affichage 3D.");
            crate::theme::curseur(ui, "Terrain détaillé", &mut self.detail_m, 100.0..=1500.0, "m", false);
            crate::theme::curseur(ui, "Routes", &mut self.routes_m, 100.0..=8000.0, "m", true)
                .on_hover_text("Routes et marquages.");
            ui.label("Au-delà de leur portée, les routes s’effacent progressivement et leur dessin n’est plus évalué.");
            ui.checkbox(&mut self.vie_marine, "Vie marine : herbiers et poissons");
            ui.checkbox(&mut self.discord, "Discord : montrer « MCF Engine », la carte et le temps passé")
                .on_hover_text(if super::discord::ID_APPLICATION.is_some() {
                    "Envoie à Discord seulement le nom de la carte et l’heure de lancement. Discord fermé : aucun effet."
                } else {
                    "Pas encore actif : l’application Discord « MCF Engine » n’est pas encore créée."
                });
            if ui.button("Enregistrer ces options").clicked() {
                let r = self.enregistrer();
                self.message = r.map_or_else(|e| e, |()| "Options enregistrées pour les prochains lancements.".into());
            }
            ui.label(&self.message);
            calques.lignes(ui);
        });
        self.ouvert = ouvert;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_bornees_et_valeurs_invalides_refusees() {
        assert!(Affichage::lire("NaN 100 200").is_none());
        assert!(Affichage::lire("100 200").is_none());
        let a = Affichage::lire("100000 -20 9000").expect("options");
        assert_eq!((a.distance_m, a.detail_m, a.routes_m), (40000.0, 100.0, 8000.0));
        assert!(a.discord, "Discord activé par défaut (ancien fichier)");
        assert!(!Affichage::lire("1000 500 2000 1 0").expect("options").discord);
        assert!(Affichage::lire("1000 500 2000 1 0 0").is_none());
    }
}

//! Notifications de l'éditeur : petites cartes empilées en haut à droite des vues, qui glissent, s'effacent
//! d'elles-mêmes et se ferment d'un clic.
//!
//! Deux façons d'en émettre :
//! - depuis un système : `ResMut<Notifications>` puis [`Notifications::pousser`] ;
//! - depuis le code qui n'a que le [`Projet`] : `projet.info(..)`, `projet.succes(..)`, `projet.echec(..)` (la
//!   barre d'état garde aussi le message), relevés à chaque image par [`afficher`].
//!
//! Un message identique au précédent encore affiché ne s'empile pas : la carte existante repart pour un tour et
//! affiche « ×2 », « ×3 »… Un message de même titre arrivé moins de [`FUSION_S`] après le précédent le remplace
//! (un champ glissé à la souris en émet un par image). Le temps restant est suspendu au survol d'une carte.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::{Projet, ZoneVues};

/// Nombre maximal de cartes à l'écran (les plus anciennes partent d'abord).
const MAX_VISIBLES: usize = 5;
/// Largeur d'une carte (points egui).
const LARGEUR: f32 = 340.0;
/// Durée de l'apparition et de la disparition (s).
const ENTREE_S: f32 = 0.22;
const SORTIE_S: f32 = 0.35;
/// Fenêtre de fusion de deux messages de même titre (s).
const FUSION_S: f32 = 0.5;

/// Gravité d'une notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Niveau {
    /// Action réussie (enregistrement, export…).
    Succes,
    /// Information.
    Info,
    /// À surveiller, sans échec.
    Attention,
    /// Échec ou refus.
    Erreur,
}

impl Niveau {
    fn couleur(self) -> egui::Color32 {
        match self {
            Self::Succes => egui::Color32::from_rgb(72, 199, 116),
            Self::Info => egui::Color32::from_rgb(64, 156, 255),
            Self::Attention => egui::Color32::from_rgb(240, 166, 60),
            Self::Erreur => egui::Color32::from_rgb(235, 87, 87),
        }
    }

    fn icone(self) -> &'static str {
        match self {
            Self::Succes => "✔",
            Self::Info => "ℹ",
            Self::Attention => "⚠",
            Self::Erreur => "✖",
        }
    }

    fn titre(self) -> &'static str {
        match self {
            Self::Succes => "Terminé",
            Self::Info => "Information",
            Self::Attention => "Attention",
            Self::Erreur => "Erreur",
        }
    }

    /// Temps d'affichage (s) : une erreur reste plus longtemps.
    fn duree_s(self) -> f32 {
        match self {
            Self::Succes => 3.5,
            Self::Info => 4.0,
            Self::Attention => 6.0,
            Self::Erreur => 8.0,
        }
    }
}

/// Une notification en attente d'affichage (émise par le [`Projet`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Nouvelle {
    pub niveau: Niveau,
    pub titre: Option<String>,
    pub texte: String,
}

#[derive(Debug, Clone)]
struct Carte {
    id: u64,
    niveau: Niveau,
    titre: String,
    texte: String,
    /// Temps déjà écoulé hors survol (s).
    age_s: f32,
    duree_s: f32,
    /// Fermeture demandée : temps écoulé depuis (s).
    fermeture_s: Option<f32>,
    repetitions: u32,
}

impl Carte {
    fn finie(&self) -> bool {
        self.fermeture_s.is_some_and(|f| f >= SORTIE_S)
    }
}

/// File des notifications affichées.
#[derive(Resource, Debug, Default)]
pub struct Notifications {
    cartes: Vec<Carte>,
    prochain: u64,
}

impl Notifications {
    /// Ajoute une notification (titre vide : titre du niveau).
    pub fn pousser(&mut self, niveau: Niveau, titre: impl Into<String>, texte: impl Into<String>) {
        let titre = titre.into();
        let titre = if titre.is_empty() {
            niveau.titre().to_string()
        } else {
            titre
        };
        let texte = texte.into();
        if let Some(c) = self.cartes.iter_mut().rev().find(|c| c.fermeture_s.is_none())
            && c.niveau == niveau
            && c.titre == titre
        {
            if c.texte == texte {
                c.repetitions += 1;
                c.age_s = c.age_s.min(ENTREE_S);
                return;
            }
            if c.age_s < ENTREE_S + FUSION_S {
                c.texte = texte;
                c.age_s = c.age_s.min(ENTREE_S);
                return;
            }
        }
        self.prochain += 1;
        self.cartes.push(Carte {
            id: self.prochain,
            niveau,
            titre,
            texte,
            age_s: 0.0,
            duree_s: niveau.duree_s(),
            fermeture_s: None,
            repetitions: 1,
        });
        // Trop de cartes : les plus anciennes s'en vont.
        let ouvertes = self.cartes.iter().filter(|c| c.fermeture_s.is_none()).count();
        for c in self
            .cartes
            .iter_mut()
            .filter(|c| c.fermeture_s.is_none())
            .take(ouvertes.saturating_sub(MAX_VISIBLES))
        {
            c.fermeture_s = Some(0.0);
        }
    }

    /// Nombre de notifications à l'écran.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.cartes.len()
    }

    /// Avance le temps de `dt` secondes ; `survolee` : la carte sous la souris (son temps est suspendu).
    fn avancer(&mut self, dt: f32, survolee: Option<u64>) {
        for c in &mut self.cartes {
            match &mut c.fermeture_s {
                Some(f) => *f += dt,
                None if Some(c.id) == survolee => {}
                None => {
                    c.age_s += dt;
                    if c.age_s >= c.duree_s {
                        c.fermeture_s = Some(0.0);
                    }
                }
            }
        }
        self.cartes.retain(|c| !c.finie());
    }
}

/// Courbe d'animation douce (sortie rapide, arrivée lente).
fn adoucir(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let u = 1.0 - t;
    1.0 - u * u * u
}

/// Message de bienvenue au lancement.
pub fn bienvenue(mut notifications: ResMut<Notifications>) {
    notifications.pousser(
        Niveau::Info,
        "Bienvenue sur MCF Engine",
        "Votre espace de création est prêt. Météo : F5 à F9, ou le bouton « Météo » en haut.",
    );
}

/// Relève les messages du projet puis dessine les cartes.
pub fn afficher(
    mut contexts: EguiContexts,
    time: Res<Time>,
    zone: Res<ZoneVues>,
    mut projet: ResMut<Projet>,
    mut notifications: ResMut<Notifications>,
    mut survolee: Local<Option<u64>>,
) -> Result {
    // Sans passer par `DerefMut` : relever les messages ne doit pas marquer le projet comme modifié.
    if !projet.nouvelles.is_empty() {
        for n in std::mem::take(&mut projet.bypass_change_detection().nouvelles) {
            notifications.pousser(n.niveau, n.titre.unwrap_or_default(), n.texte);
        }
    }
    // Pas de temps borné : une image lente (ouverture d'une grande carte) ne doit pas consommer la durée
    // d'affichage avant que l'utilisateur ait pu lire.
    notifications.avancer(time.delta_secs().min(1.0 / 30.0), *survolee);
    *survolee = None;
    if notifications.cartes.is_empty() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;

    // Coin haut droit des vues (le panneau de droite et la barre du haut ne sont jamais recouverts).
    let coin = if zone.rect.width() > 0.0 {
        egui::pos2(zone.rect.max.x - 16.0, zone.rect.min.y + 16.0)
    } else {
        ctx.viewport_rect().right_top() + egui::vec2(-16.0, 56.0)
    };
    let mut y = coin.y;
    let mut a_fermer = None;
    // La plus récente en haut.
    for c in notifications.cartes.iter().rev() {
        let entree = adoucir(c.age_s / ENTREE_S);
        let sortie = c.fermeture_s.map_or(1.0, |f| 1.0 - adoucir(f / SORTIE_S));
        let opacite = entree.min(sortie);
        // Glisse depuis la droite à l'entrée, repart vers la droite à la sortie.
        let decalage = (1.0 - opacite) * 48.0;
        let rep = egui::Area::new(egui::Id::new(("notification", c.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(coin.x - LARGEUR + decalage, y))
            .interactable(true)
            .show(ctx, |ui| {
                ui.multiply_opacity(opacite);
                carte(ui, c)
            });
        let (rect, fermer) = (rep.response.rect, rep.inner);
        if rep.response.hovered() || rep.response.contains_pointer() {
            *survolee = Some(c.id);
        }
        if fermer || rep.response.clicked() {
            a_fermer = Some(c.id);
        }
        // Les cartes du dessous remontent en douceur quand une carte s'en va.
        y += (rect.height() + 10.0) * sortie.max(0.0);
    }
    if let Some(id) = a_fermer
        && let Some(c) = notifications.cartes.iter_mut().find(|c| c.id == id)
        && c.fermeture_s.is_none()
    {
        c.fermeture_s = Some(0.0);
    }
    ctx.request_repaint();
    Ok(())
}

/// Dessine une carte ; renvoie vrai si sa croix a été cliquée.
fn carte(ui: &mut egui::Ui, c: &Carte) -> bool {
    let accent = c.niveau.couleur();
    let mut fermer = false;
    let cadre = egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(22, 26, 33, 245))
        .stroke(egui::Stroke::new(1.0, egui::Color32::from_white_alpha(18)))
        .corner_radius(10)
        .inner_margin(egui::Margin {
            left: 18,
            right: 12,
            top: 12,
            bottom: 14,
        })
        .shadow(egui::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: egui::Color32::from_black_alpha(110),
        })
        .show(ui, |ui| {
            ui.set_width(LARGEUR - 30.0);
            ui.horizontal_top(|ui| {
                // Pastille ronde de l'icône.
                let (r, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(r.center(), 14.0, accent.gamma_multiply(0.22));
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    c.niveau.icone(),
                    egui::FontId::proportional(15.0),
                    accent,
                );
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.set_width(LARGEUR - 30.0 - 28.0 - 12.0 - 22.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(&c.titre)
                                .strong()
                                .size(15.0)
                                .color(egui::Color32::WHITE),
                        );
                        if c.repetitions > 1 {
                            ui.label(
                                egui::RichText::new(format!("×{}", c.repetitions))
                                    .small()
                                    .color(accent),
                            );
                        }
                    });
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&c.texte)
                                .size(13.5)
                                .color(egui::Color32::from_rgb(196, 202, 212)),
                        )
                        .wrap(),
                    );
                });
                let croix = ui.add(
                    egui::Button::new(egui::RichText::new("×").size(16.0).weak())
                        .frame(false)
                        .small(),
                );
                fermer = croix.on_hover_text("Fermer").clicked();
            });
        });
    // Liseré de couleur à gauche et barre du temps restant en bas.
    let r = cadre.response.rect;
    let p = ui.painter();
    p.rect_filled(
        egui::Rect::from_min_max(r.left_top(), egui::pos2(r.left() + 4.0, r.bottom())),
        egui::CornerRadius {
            nw: 10,
            sw: 10,
            ne: 0,
            se: 0,
        },
        accent,
    );
    let reste = if c.fermeture_s.is_some() {
        0.0
    } else {
        (1.0 - c.age_s / c.duree_s).clamp(0.0, 1.0)
    };
    let bas = r.bottom() - 4.0;
    let (g, d) = (r.left() + 14.0, r.right() - 12.0);
    p.line_segment(
        [egui::pos2(g, bas), egui::pos2(d, bas)],
        egui::Stroke::new(2.0, egui::Color32::from_white_alpha(14)),
    );
    p.line_segment(
        [egui::pos2(g, bas), egui::pos2(g + (d - g) * reste, bas)],
        egui::Stroke::new(2.0, accent.gamma_multiply(0.85)),
    );
    fermer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_repete_ne_s_empile_pas() {
        let mut n = Notifications::default();
        n.pousser(Niveau::Info, "", "Enregistré.");
        n.pousser(Niveau::Info, "", "Enregistré.");
        assert_eq!(n.len(), 1);
        assert_eq!(n.cartes[0].repetitions, 2);
        n.pousser(Niveau::Erreur, "", "Enregistré.");
        assert_eq!(n.len(), 2);
    }

    #[test]
    fn glisser_un_champ_met_a_jour_la_meme_carte() {
        let mut n = Notifications::default();
        for i in 0..30 {
            n.pousser(Niveau::Info, "", format!("Hauteur : {i} m."));
            n.avancer(1.0 / 60.0, None);
        }
        assert_eq!(n.len(), 1);
        assert_eq!(n.cartes[0].texte, "Hauteur : 29 m.");
        // Une autre action, plus tard, s'empile.
        n.avancer(1.0, None);
        n.pousser(Niveau::Info, "", "Point retiré.");
        assert_eq!(n.len(), 2);
    }

    #[test]
    fn au_plus_cinq_cartes_ouvertes() {
        let mut n = Notifications::default();
        for i in 0..8 {
            n.pousser(Niveau::Info, "", format!("message {i}"));
            // Au-delà de la fenêtre de fusion : chaque message a sa carte.
            n.avancer(ENTREE_S + FUSION_S, None);
        }
        let ouvertes = n.cartes.iter().filter(|c| c.fermeture_s.is_none()).count();
        assert_eq!(ouvertes, MAX_VISIBLES);
        // Les plus anciennes partent, puis disparaissent.
        n.avancer(SORTIE_S + 0.01, None);
        assert_eq!(n.len(), MAX_VISIBLES);
        assert_eq!(n.cartes[0].texte, "message 3");
    }

    #[test]
    fn expire_sauf_au_survol() {
        let mut n = Notifications::default();
        n.pousser(Niveau::Succes, "", "ok");
        let id = n.cartes[0].id;
        n.avancer(100.0, Some(id));
        assert_eq!(n.len(), 1, "survolée : le temps est suspendu");
        n.avancer(Niveau::Succes.duree_s(), None);
        n.avancer(SORTIE_S, None);
        assert_eq!(n.len(), 0);
    }
}

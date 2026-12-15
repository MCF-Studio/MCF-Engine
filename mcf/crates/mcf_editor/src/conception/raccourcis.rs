//! Aide des raccourcis de l'éditeur de carte : bouton « ⌨ Raccourcis » de la barre d'outils, ou touche H.
//!
//! Les touches sont écrites telles qu'elles sont marquées sur un clavier AZERTY (celui de l'équipe) ; le code lit
//! les touches physiques (`KeyCode`), donc Z / Q / S / D restent sous les doigts en QWERTY (W / A / S / D).
//! Tenir cette liste à jour quand un raccourci change : c'est la seule aide que voient les cartographes.

use bevy_egui::egui;

/// Raccourcis par rubrique : (touches, effet).
const RUBRIQUES: &[(&str, &[(&str, &str)])] = &[
    (
        "Général",
        &[
            ("Ctrl+Z", "annuler"),
            ("Ctrl+Y · Ctrl+Maj+Z", "refaire"),
            ("Ctrl+S", "enregistrer"),
            (
                "1 … 9",
                "aller à l'étape (Cadre, Relief, Eau, Réseau, Sol, Nature, Quartiers, Bâti, Exporter)",
            ),
            ("²", "outil de sélection de l'étape"),
            (
                "Échap",
                "abandonner le tracé, arrêter la pose, puis désélectionner",
            ),
            ("B", "bibliothèque d'assets"),
            ("H", "cette aide"),
            ("F5 … F9", "météo : Clair, Nuageux, Pluie, Tempête, Neige"),
        ],
    ),
    (
        "Vues et caméra",
        &[
            ("Tab", "Plan ↔ 3D (avec mini-carte)"),
            ("Maj+Tab", "Plan et 3D côte à côte"),
            ("F1 · F2 · F3", "Plan seul · 3D + mini-carte · Plan + 3D"),
            ("F", "la 3D regarde le point sous la souris"),
            ("Plan : molette", "zoom vers le curseur"),
            (
                "Plan : clic droit / molette maintenus",
                "déplacer la vue (aussi les flèches)",
            ),
            (
                "3D : clic droit maintenu",
                "regarder autour (la caméra tourne sur place)",
            ),
            (
                "3D : Alt + clic droit maintenu",
                "tourner autour du point sous la souris",
            ),
            (
                "Clic droit sans bouger",
                "jouer d'ici, ou sélectionner les mêmes (à l'écran, dans un rayon)",
            ),
            (
                "P · V · N",
                "se promener · conduire · naviguer depuis le point sous la souris",
            ),
            ("3D : clic molette maintenu", "glisser la vue"),
            (
                "3D : molette",
                "avancer vers le point sous la souris (jusqu'à 30 cm) / reculer",
            ),
            (
                "3D : Z Q S D",
                "se déplacer, vitesse selon la hauteur au-dessus du sol (Maj : ×4, Alt : ×¼)",
            ),
            ("3D : A / E", "monter / descendre"),
        ],
    ),
    (
        "Sélection et transformation",
        &[
            ("Clic", "sélectionner"),
            ("Ctrl+clic", "ajouter à la sélection / en retirer"),
            (
                "Glisser depuis le vide",
                "rectangle de sélection (Ctrl : ajouter)",
            ),
            ("Maj+clic", "sélectionner depuis n'importe quel outil"),
            ("G", "afficher / masquer le gizmo"),
            ("R · Maj+R", "tourner de 90° · de −90° (aussi la pose en cours)"),
            (
                "Gizmo : flèches",
                "déplacer sur X (rouge), Y (vert, 3D), Z (bleu)",
            ),
            ("Gizmo : carré blanc", "déplacer librement au sol"),
            ("Gizmo : anneau vert", "tourner (cap)"),
            (
                "Gizmo : anneaux rouge et bleu",
                "incliner (3D, un seul bâtiment modélisé ou objet)",
            ),
            (
                "Alt pendant le geste",
                "sans crans (bouton ⊞ Aimant de la barre d'outils : pas réglables)",
            ),
            (
                "Maj pendant le geste",
                "mouvement fin : dix fois plus lent, pour placer au millimètre",
            ),
            ("Suppr", "supprimer la sélection"),
            ("Ctrl+C · Ctrl+X", "copier · couper la sélection"),
            ("Ctrl+V", "coller sous la souris"),
            ("Ctrl+D", "dupliquer juste à côté"),
        ],
    ),
    (
        "Tracés (routes, zones, rivières, grottes, lignes)",
        &[
            ("Clic", "ajouter un point"),
            ("Double-clic · Entrée", "terminer"),
            ("Retour arrière", "retirer le dernier point"),
            ("Alt", "sans accroche aux routes existantes"),
            (
                "Ctrl+clic (tronçon sélectionné)",
                "insérer / supprimer un point de contrôle",
            ),
        ],
    ),
    (
        "Relief",
        &[
            ("Clic maintenu", "sculpter avec le pinceau"),
            ("Ctrl+clic", "prendre l'altitude visée par « Aplanir »"),
            ("Ctrl+clic (calque)", "prendre le gris visé par « Niveau »"),
        ],
    ),
    (
        "Bibliothèque",
        &[
            (
                "Glisser une vignette sur la carte",
                "poser l'objet là où on lâche",
            ),
            (
                "Double-clic sur une vignette",
                "poser à la chaîne : un clic par objet, R tourne, Échap finit",
            ),
        ],
    ),
    (
        "Murs et barrières en ligne",
        &[
            ("Bibliothèque → Tracer une ligne…", "choisir le modèle à répéter"),
            ("Glisser · ou deux clics", "définir le début et la fin du segment"),
            ("Entrée", "poser toute la ligne en une seule annulation"),
            ("R", "inverser le côté des éléments"),
            ("Échap", "abandonner le trait, puis quitter l'outil"),
        ],
    ),
    (
        "Promenade (P)",
        &[
            ("Z Q S D", "marcher (Maj : courir)"),
            ("C", "traverser les murs ou non"),
            ("Échap · P", "quitter"),
        ],
    ),
    (
        "Navigation (N)",
        &[
            ("Q / D", "barre"),
            ("Z / S", "envoyer / réduire la toile"),
            ("P", "marcher depuis le pont arrière / reprendre le poste"),
            ("Tab", "changer de navire"),
            ("M", "navigation simple / experte"),
            ("A / E", "border / choquer les voiles (experte)"),
            ("Échap · N", "quitter"),
        ],
    ),
];

/// Bouton de la barre du haut.
pub fn bouton(ui: &mut egui::Ui, ouverte: &mut bool, compact: bool) {
    if crate::theme::bouton_outil(ui, "⌨", if compact { "" } else { "Raccourcis" }, *ouverte)
        .on_hover_text("Toutes les touches et gestes de l'éditeur (H).")
        .clicked()
    {
        *ouverte = !*ouverte;
    }
}

/// Fenêtre d'aide.
pub fn fenetre(ctx: &egui::Context, ouverte: &mut bool) {
    if !*ouverte {
        return;
    }
    egui::Window::new("⌨ Raccourcis de l'éditeur")
        .open(ouverte)
        .default_size([720.0, 560.0])
        .resizable(true)
        .collapsible(true)
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new("Touches d'un clavier AZERTY. H ouvre et ferme cette fenêtre.")
                    .small()
                    .weak(),
            );
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (titre, lignes) in RUBRIQUES {
                        egui::CollapsingHeader::new(egui::RichText::new(*titre).strong())
                            .default_open(true)
                            .show(ui, |ui| {
                                egui::Grid::new(("raccourcis", *titre))
                                    .num_columns(2)
                                    .spacing([18.0, 4.0])
                                    .striped(true)
                                    .show(ui, |ui| {
                                        for (touches, effet) in *lignes {
                                            ui.label(egui::RichText::new(*touches).monospace().strong());
                                            ui.label(*effet);
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les raccourcis demandés par Aroun figurent dans l'aide (G gizmo, R rotation, copier / coller / dupliquer).
    #[test]
    fn aide_complete() {
        let tout: Vec<&str> = RUBRIQUES
            .iter()
            .flat_map(|(_, l)| l.iter().map(|(t, _)| *t))
            .collect();
        for t in [
            "G",
            "R · Maj+R",
            "Ctrl+V",
            "Ctrl+D",
            "Ctrl+C · Ctrl+X",
            "Suppr",
            "H",
        ] {
            assert!(tout.contains(&t), "{t} manque à l'aide");
        }
    }
}

//! Navigation commune aux arbres des scènes et des interfaces. Le filtre ne modifie
//! ni le document ni les branches repliées. Les résultats suivent l'ordre de l'arbre.

use std::collections::{HashMap, HashSet};

use bevy_egui::egui;
use mcf_scene::{Entite, GenreCollision, GenreLumiere, IdEntite};
use mcf_ui::{Contenu, Element};

use crate::{icones, theme};

pub trait Noeud {
    fn liens(&self) -> (IdEntite, Option<IdEntite>);
    fn champs(&self, ajouter: &mut dyn FnMut(&str));
}

impl Noeud for Entite {
    fn liens(&self) -> (IdEntite, Option<IdEntite>) {
        (self.id, self.parent)
    }

    fn champs(&self, ajouter: &mut dyn FnMut(&str)) {
        ajouter(&self.nom);
        if let Some(modele) = &self.modele {
            ajouter("modèle");
            ajouter(modele);
        }
        if let Some(source) = &self.instance {
            ajouter("prefab");
            ajouter(source);
        }
        if let Some(l) = &self.lumiere {
            ajouter(match l.genre {
                GenreLumiere::Soleil => "lumière soleil",
                GenreLumiere::Spot => "lumière spot",
                GenreLumiere::Point => "lumière ponctuelle",
            });
        }
        if self.camera.is_some() {
            ajouter("caméra");
        }
        if let Some(a) = &self.apparition {
            ajouter("apparition");
            ajouter(&a.groupe);
        }
        if let Some(c) = &self.collision {
            ajouter("collision");
            if c.genre == GenreCollision::Declencheur {
                ajouter("zone déclencheur");
            }
        }
        for c in &self.comportements {
            ajouter("comportement");
            ajouter(&c.nom);
        }
    }
}

impl Noeud for Element {
    fn liens(&self) -> (IdEntite, Option<IdEntite>) {
        (self.id, self.parent)
    }

    fn champs(&self, ajouter: &mut dyn FnMut(&str)) {
        ajouter(&self.nom);
        ajouter(self.contenu.genre());
        match &self.contenu {
            Contenu::Panneau(_) | Contenu::Barre(_) => {}
            Contenu::Texte(t) => ajouter(&t.texte),
            Contenu::Image(i) => ajouter(&i.image),
            Contenu::Bouton(b) => {
                ajouter(&b.texte);
                ajouter(&b.action);
            }
            Contenu::Case(c) => {
                ajouter(&c.texte);
                ajouter(&c.action);
            }
            Contenu::Saisie(s) => {
                ajouter(&s.indice);
                ajouter(&s.valeur);
                ajouter(&s.action);
            }
            Contenu::Curseur(c) => ajouter(&c.action),
            Contenu::Choix(c) => {
                ajouter(&c.action);
                for option in &c.options {
                    ajouter(option);
                }
            }
            Contenu::Onglets(o) => {
                ajouter(&o.action);
                for titre in &o.onglets {
                    ajouter(titre);
                }
            }
        }
    }
}

fn normaliser(s: &str, sortie: &mut String) {
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'â' | 'ä' => sortie.push('a'),
            'é' | 'è' | 'ê' | 'ë' => sortie.push('e'),
            'î' | 'ï' => sortie.push('i'),
            'ô' | 'ö' => sortie.push('o'),
            'ù' | 'û' | 'ü' => sortie.push('u'),
            'ç' => sortie.push('c'),
            'œ' => sortie.push_str("oe"),
            '\u{300}'..='\u{36f}' => {}
            _ => sortie.push(c),
        }
    }
}

pub struct Ligne {
    pub indice: usize,
    pub profondeur: usize,
    pub repliable: bool,
    pub replie: bool,
    pub resultat: bool,
}

#[derive(Default)]
pub struct Hierarchie {
    document: Option<String>,
    generation: Option<u64>,
    filtre: String,
    replies: HashSet<IdEntite>,
    pub lignes: Vec<Ligne>,
    resultats: Vec<IdEntite>,
    pub centrer: Option<IdEntite>,
}

impl Hierarchie {
    pub fn basculer(&mut self, id: IdEntite) {
        if !self.replies.remove(&id) {
            self.replies.insert(id);
        }
        self.generation = None;
    }

    pub fn filtree(&self) -> bool {
        !self.filtre.trim().is_empty()
    }

    fn reconstruire(&mut self, noeuds: &[impl Noeud]) {
        self.lignes.clear();
        self.resultats.clear();
        let mut requete = String::new();
        normaliser(&self.filtre, &mut requete);
        let mots: Vec<_> = requete.split_whitespace().collect();
        let mut enfants = HashMap::<_, Vec<usize>>::new();
        let mut texte = String::new();
        let mut visibles = HashSet::new();
        let mut trouves = HashSet::new();
        for (i, n) in noeuds.iter().enumerate() {
            let (id, parent) = n.liens();
            enfants.entry(parent).or_default().push(i);
            if !mots.is_empty() {
                texte.clear();
                n.champs(&mut |s| {
                    normaliser(s, &mut texte);
                    texte.push(' ');
                });
                if mots.iter().all(|mot| texte.contains(mot)) {
                    trouves.insert(id);
                }
            }
        }
        if !mots.is_empty() {
            // Les parents ne précèdent pas forcément les enfants dans le fichier.
            let parents: HashMap<_, _> = noeuds.iter().map(Noeud::liens).collect();
            for &id in &trouves {
                let mut courant = Some(id);
                while let Some(cle) = courant {
                    if !visibles.insert(cle) {
                        break;
                    }
                    courant = parents.get(&cle).copied().flatten();
                }
            }
        }
        let mut pile = vec![(None::<usize>, 0)];
        // Parcours en profondeur, frères dans l'ordre du document.
        while let Some((indice, profondeur)) = pile.pop() {
            let parent = if let Some(i) = indice {
                let id = noeuds[i].liens().0;
                if !mots.is_empty() && !visibles.contains(&id) {
                    continue;
                }
                let resultat = trouves.contains(&id);
                if resultat {
                    self.resultats.push(id);
                }
                let replie = mots.is_empty() && self.replies.contains(&id);
                self.lignes.push(Ligne {
                    indice: i,
                    profondeur,
                    resultat,
                    replie,
                    repliable: mots.is_empty() && enfants.contains_key(&Some(id)),
                });
                if replie {
                    continue;
                }
                Some(id)
            } else {
                None
            };
            if let Some(sous) = enfants.get(&parent) {
                let niveau = profondeur + usize::from(parent.is_some());
                pile.extend(sous.iter().rev().map(|&i| (Some(i), niveau)));
            }
        }
    }

    /// Revenir à la sélection du canevas ou de la vue 3D sans ouvrir les branches voisines.
    fn reveler(&mut self, id: IdEntite, noeuds: &[impl Noeud]) {
        let parents: HashMap<_, _> = noeuds.iter().map(Noeud::liens).collect();
        self.filtre.clear();
        let mut courant = id;
        for _ in 0..noeuds.len() {
            let Some(&Some(parent)) = parents.get(&courant) else {
                break;
            };
            self.replies.remove(&parent);
            courant = parent;
        }
        self.generation = None;
        self.centrer = Some(id);
    }

    fn naviguer(&mut self, selection: &mut Option<IdEntite>, precedent: bool) {
        let n = self.resultats.len();
        if n == 0 {
            return;
        }
        let position = self.resultats.iter().position(|&id| Some(id) == *selection);
        let i = if precedent {
            (position.unwrap_or(0) + n - 1) % n
        } else {
            position.map_or(0, |i| (i + 1) % n)
        };
        *selection = Some(self.resultats[i]);
        self.centrer = *selection;
    }

    pub fn preparer(
        &mut self,
        ui: &mut egui::Ui,
        document: Option<&str>,
        generation: u64,
        noeuds: &[impl Noeud],
        selection: &mut Option<IdEntite>,
    ) {
        if self.document.as_deref() != document {
            *self = Self {
                document: document.map(str::to_owned),
                ..Self::default()
            };
        }
        self.centrer = None;
        let mut direction = None;
        let mut modifie = false;
        if document.is_some() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.spacing_mut().button_padding.x = 4.0;
                ui.label(egui::RichText::new(icones::CHERCHER).color(theme::couleur::TEXTE_FAIBLE));
                let id = ui.make_persistent_id("recherche_hierarchie");
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
                    ui.memory_mut(|m| m.request_focus(id));
                }
                if ui.memory(|m| m.has_focus(id)) {
                    direction = ui.input_mut(|i| {
                        if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Enter) {
                            Some(true)
                        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                            Some(false)
                        } else {
                            None
                        }
                    });
                }
                let champ = ui.add(
                    egui::TextEdit::singleline(&mut self.filtre)
                        .id(id)
                        .return_key(None)
                        .hint_text("Rechercher · Ctrl+F")
                        .char_limit(128)
                        .desired_width((ui.available_width() - 68.0).max(40.0)),
                );
                let champ = champ.on_hover_text("Nom, type ou contenu · Entrée pour parcourir les résultats");
                modifie = champ.changed();
                let echap = (champ.has_focus() || champ.lost_focus())
                    && ui.input(|i| i.key_pressed(egui::Key::Escape));
                if echap
                    || (!self.filtre.is_empty()
                        && ui
                            .small_button(icones::FERMER)
                            .on_hover_text("Effacer la recherche (Échap)")
                            .clicked())
                {
                    self.filtre.clear();
                    modifie = true;
                    champ.surrender_focus();
                }
                if let Some(id) = *selection
                    && ui
                        .small_button(icones::CIBLE)
                        .on_hover_text("Retrouver la sélection dans l’arbre complet")
                        .clicked()
                {
                    self.reveler(id, noeuds);
                }
            });
        }
        if modifie || self.generation != Some(generation) {
            self.reconstruire(noeuds);
            self.generation = Some(generation);
        }
        if self.filtree() {
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding.x = 4.0;
                let n = self.resultats.len();
                if n == 0 {
                    ui.weak("Aucun résultat");
                    return;
                }
                let rang = self.resultats.iter().position(|&id| Some(id) == *selection);
                let compteur = match rang {
                    Some(i) => format!("{} / {n}", i + 1),
                    None if n == 1 => "1 résultat".into(),
                    None => format!("{n} résultats"),
                };
                ui.label(compteur);
                if ui
                    .small_button(icones::FLECHE_HAUT)
                    .on_hover_text("Précédent (Maj+Entrée)")
                    .clicked()
                {
                    direction = Some(true);
                }
                if ui
                    .small_button(icones::FLECHE_BAS)
                    .on_hover_text("Suivant (Entrée)")
                    .clicked()
                {
                    direction = Some(false);
                }
            });
            if let Some(precedent) = direction {
                self.naviguer(selection, precedent);
            } else if modifie {
                self.centrer = self.resultats.first().copied();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers};

    #[test]
    fn recherche_scene_sous_un_parent_replie_et_retour_a_la_selection() {
        let racine = Entite::nouvelle("Quartier");
        let mut parent = Entite::nouvelle("Maison");
        parent.parent = Some(racine.id);
        let mut cible = Entite::nouvelle("Entrée");
        cible.modele = Some("porte_verte".into());
        cible.parent = Some(parent.id);
        cible.visible = false;
        let mut autre = Entite::nouvelle("Jardin");
        autre.parent = Some(racine.id);
        let id = cible.id;
        let voisin = autre.id;
        let scene = [cible, racine, autre, parent];
        let mut h = Hierarchie::default();
        h.basculer(scene[1].id);
        h.basculer(voisin);
        h.filtre = "  PORTE entree modèle ".into();
        h.reconstruire(&scene);
        assert_eq!(h.resultats, [id]);
        assert_eq!(
            h.lignes
                .iter()
                .map(|l| (l.indice, l.profondeur))
                .collect::<Vec<_>>(),
            [(1, 0), (3, 1), (0, 2)]
        );
        assert!(h.lignes.iter().all(|l| !l.repliable));
        h.filtre.clear();
        h.reconstruire(&scene);
        assert_eq!(h.lignes.len(), 1);
        assert!(h.lignes[0].replie);
        h.reveler(id, &scene);
        h.reconstruire(&scene);
        assert_eq!(h.replies, HashSet::from([voisin]));
        assert_eq!(h.centrer, Some(id));
        assert_eq!(h.lignes.len(), 4);
    }

    #[test]
    fn grande_scene_resultats_en_ordre_visuel_sans_compter_les_parents() {
        let n = mcf_scene::format::MAX_ENTITES;
        let mut scene: Vec<_> = (0..n).map(|_| Entite::nouvelle("Décor")).collect();
        // La première racine a son résultat en fin de fichier, la suivante en début.
        scene[n - 1].parent = Some(scene[0].id);
        scene[n - 1].nom = "Porte nord".into();
        scene[2].parent = Some(scene[1].id);
        scene[2].nom = "Porte sud".into();
        let mut h = Hierarchie {
            filtre: "porte".into(),
            ..Default::default()
        };
        h.reconstruire(&scene);
        assert_eq!(h.lignes.len(), 4);
        assert_eq!(h.resultats, [scene[n - 1].id, scene[2].id]);
        h.filtre.clear();
        h.reconstruire(&scene);
        assert_eq!(h.lignes.len(), n);
    }

    #[test]
    fn recherche_interface_par_libelle_et_action() {
        let bouton = mcf_ui::Bouton {
            texte: "Créer un personnage".into(),
            action: "ouvrir_avatar".into(),
            ..Default::default()
        };
        let elements = [Element::nouveau("Principal", Contenu::Bouton(bouton))];
        let mut h = Hierarchie::default();
        for recherche in ["avatar creer", "BOUTON principal", "cre\u{301}er"] {
            h.filtre = recherche.into();
            h.reconstruire(&elements);
            assert_eq!(h.resultats, [elements[0].id]);
        }
        h.filtre = "bouton quitter".into();
        h.reconstruire(&elements);
        assert!(h.lignes.is_empty());
        let mut selection = Some(elements[0].id);
        h.naviguer(&mut selection, false);
        assert_eq!(selection, Some(elements[0].id));
    }

    fn touche(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn clavier_navigation_circulaire_et_invalidation_du_filtre() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::polices::definitions());
        theme::appliquer(&ctx);
        let mut h = Hierarchie::default();
        let mut scene = [Entite::nouvelle("Façade A"), Entite::nouvelle("Façade B")];
        let mut selection = None;
        let mut image = |scene: &[Entite], document: &str, generation, events: Vec<Event>, modifiers| {
            let mut sortie = ctx.run_ui(
                egui::RawInput {
                    events: std::iter::once(Event::ModifiersChanged(modifiers))
                        .chain(events)
                        .collect(),
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(196.0);
                    h.preparer(ui, Some(document), generation, scene, &mut selection);
                    assert!(
                        ui.min_rect().width() <= 197.0,
                        "barre trop large : {}",
                        ui.min_rect().width()
                    );
                },
            );
            sortie.textures_delta.clear();
            (selection, h.resultats.len(), h.filtree())
        };
        image(&scene, "a", 1, vec![], Modifiers::NONE);
        image(
            &scene,
            "a",
            1,
            vec![touche(Key::F, Modifiers::COMMAND)],
            Modifiers::COMMAND,
        );
        assert_eq!(
            image(
                &scene,
                "a",
                1,
                vec![Event::Text("facade".into())],
                Modifiers::NONE
            ),
            (None, 2, true)
        );
        for (m, indice) in [(Modifiers::NONE, 0), (Modifiers::SHIFT, 1), (Modifiers::NONE, 0)] {
            let etat = image(&scene, "a", 1, vec![touche(Key::Enter, m)], m);
            assert_eq!(etat, (Some(scene[indice].id), 2, true));
        }
        scene[0].nom = "Mur".into();
        assert_eq!(image(&scene, "a", 2, vec![], Modifiers::NONE).1, 1);
        let etat = image(
            &scene,
            "a",
            2,
            vec![touche(Key::Escape, Modifiers::NONE)],
            Modifiers::NONE,
        );
        assert_eq!(etat, (Some(scene[0].id), 0, false));
        image(
            &scene,
            "a",
            2,
            vec![touche(Key::F, Modifiers::COMMAND)],
            Modifiers::COMMAND,
        );
        assert!(image(&scene, "a", 2, vec![Event::Text("mur".into())], Modifiers::NONE).2);
        assert!(!image(&scene, "b", 2, vec![], Modifiers::NONE).2);
    }
}

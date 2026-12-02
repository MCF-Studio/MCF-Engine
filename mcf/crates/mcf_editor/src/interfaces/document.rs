//! Document de l'éditeur d'interfaces : projet ouvert, interface en cours, sélection, annuler / refaire,
//! presse-papiers.
//!
//! Annuler / refaire par **instantanés** (une interface est bornée à 5 000 éléments) : l'interface modifie
//! `interface` directement puis appelle [`Document::toucher`] ; l'instantané n'est pris qu'à la fin du geste (souris
//! relâchée, saisie terminée) : un glisser = une seule annulation.

use std::collections::HashMap;

use mcf_ui::format::MAX_ELEMENTS;
use mcf_ui::{Contenu, Element, IdEntite, Interface, Projet};

/// Instantanés gardés au plus.
const MAX_HISTORIQUE: usize = 200;

/// Projet et interface ouverts.
pub struct Document {
    /// Projet ouvert (`None` : ouverture refusée).
    pub projet: Option<Projet>,
    /// Interfaces du projet (identifiants triés).
    pub liste: Vec<String>,
    /// Images du projet (noms triés).
    pub images: Vec<String>,
    /// Incrémenté quand les images du projet changent (rechargement).
    pub generation_images: u64,
    /// Identifiant de l'interface ouverte (`None` : rien d'ouvert).
    pub ouverte: Option<String>,
    /// L'interface éditée.
    pub interface: Interface,
    /// Élément sélectionné.
    pub selection: Option<IdEntite>,
    /// Incrémenté à chaque modification de `interface` (le canevas se reconstruit).
    pub generation: u64,
    /// Modifié depuis le dernier enregistrement.
    pub modifie: bool,
    /// Dernier message de la barre d'état.
    pub message: String,
    /// Le message est une erreur.
    pub erreur: bool,
    /// Éléments copiés (un sous-arbre, racine d'abord).
    presse_papiers: Vec<Element>,
    passe: Vec<(Interface, Option<IdEntite>)>,
    futur: Vec<(Interface, Option<IdEntite>)>,
    reference: Interface,
    generation_reference: u64,
}

impl Document {
    /// Document sur un projet (ou sur une erreur d'ouverture). Ouvre la première interface s'il y en a.
    pub fn nouveau(projet: Result<Projet, String>) -> Self {
        let (projet, message, erreur) = match projet {
            Ok(p) => {
                let m = format!("Projet {} ouvert.", p.racine().display());
                (Some(p), m, false)
            }
            Err(e) => (None, format!("Projet refusé : {e}"), true),
        };
        let interface = Interface::nouvelle("Nouvelle interface");
        let mut d = Self {
            projet,
            liste: Vec::new(),
            images: Vec::new(),
            generation_images: 1,
            ouverte: None,
            reference: interface.clone(),
            interface,
            selection: None,
            generation: 1,
            modifie: false,
            message,
            erreur,
            presse_papiers: Vec::new(),
            passe: Vec::new(),
            futur: Vec::new(),
            generation_reference: 1,
        };
        d.relister();
        d.relister_images();
        if let Some(premiere) = d.liste.first().cloned() {
            d.ouvrir(&premiere);
        }
        d
    }

    /// Message d'information.
    pub fn info(&mut self, m: impl Into<String>) {
        self.message = m.into();
        self.erreur = false;
    }

    /// Message d'erreur.
    pub fn echec(&mut self, m: impl Into<String>) {
        self.message = m.into();
        self.erreur = true;
    }

    /// Relit la liste des interfaces.
    pub fn relister(&mut self) {
        if let Some(p) = &self.projet {
            match p.lister() {
                Ok(l) => self.liste = l,
                Err(e) => self.echec(e),
            }
        }
    }

    /// Relit la liste des images (et demande leur rechargement).
    pub fn relister_images(&mut self) {
        if let Some(p) = &self.projet {
            match p.lister_images() {
                Ok(l) => self.images = l,
                Err(e) => self.echec(e),
            }
        }
        self.generation_images += 1;
    }

    /// L'interface a changé (le canevas se reconstruit ; l'instantané viendra à la fin du geste).
    pub fn toucher(&mut self) {
        self.generation += 1;
    }

    /// Prend l'instantané si l'interface a changé depuis le dernier. À appeler quand aucun geste n'est en cours.
    pub fn valider_geste(&mut self) {
        if self.generation == self.generation_reference {
            return;
        }
        self.generation_reference = self.generation;
        if self.interface == self.reference {
            return;
        }
        let avant = std::mem::replace(&mut self.reference, self.interface.clone());
        self.passe.push((avant, self.selection));
        if self.passe.len() > MAX_HISTORIQUE {
            self.passe.remove(0);
        }
        self.futur.clear();
        self.modifie = true;
    }

    /// Annuler possible.
    pub fn peut_annuler(&self) -> bool {
        !self.passe.is_empty() || self.generation != self.generation_reference
    }

    /// Refaire possible.
    pub fn peut_refaire(&self) -> bool {
        !self.futur.is_empty()
    }

    /// Annule la dernière modification.
    pub fn annuler(&mut self) {
        self.valider_geste();
        if let Some((i, sel)) = self.passe.pop() {
            let courant = std::mem::replace(&mut self.interface, i);
            self.futur.push((courant, self.selection));
            self.apres_historique(sel);
        }
    }

    /// Refait la dernière modification annulée.
    pub fn refaire(&mut self) {
        self.valider_geste();
        if let Some((i, sel)) = self.futur.pop() {
            let courant = std::mem::replace(&mut self.interface, i);
            self.passe.push((courant, self.selection));
            self.apres_historique(sel);
        }
    }

    fn apres_historique(&mut self, selection: Option<IdEntite>) {
        self.reference = self.interface.clone();
        self.generation += 1;
        self.generation_reference = self.generation;
        self.selection = selection.filter(|id| self.interface.index(*id).is_some());
        self.modifie = true;
    }

    fn remplacer(&mut self, id: Option<String>, interface: Interface) {
        self.ouverte = id;
        self.reference = interface.clone();
        self.interface = interface;
        self.passe.clear();
        self.futur.clear();
        self.selection = None;
        self.generation += 1;
        self.generation_reference = self.generation;
        self.modifie = false;
    }

    // -----------------------------------------------------------------------------------------------------------
    // Fichiers
    // -----------------------------------------------------------------------------------------------------------

    /// Ouvre une interface du projet (les modifications non enregistrées sont perdues : l'appelant confirme).
    pub fn ouvrir(&mut self, id: &str) {
        let Some(p) = &self.projet else { return };
        match p.lire(id) {
            Ok(i) => {
                let n = i.elements.len();
                self.remplacer(Some(id.to_string()), i);
                self.info(format!("« {id} » ouverte ({n} éléments)."));
            }
            Err(e) => self.echec(e),
        }
    }

    /// Enregistre l'interface ouverte (validée, écriture atomique).
    pub fn enregistrer(&mut self) {
        self.valider_geste();
        let (Some(p), Some(id)) = (&self.projet, self.ouverte.clone()) else {
            self.echec("Aucune interface ouverte : créez-en une dans la liste à gauche.");
            return;
        };
        match p.ecrire(&id, &self.interface) {
            Ok(()) => {
                self.modifie = false;
                self.info(format!("« {id} » enregistrée."));
            }
            Err(e) => self.echec(format!("Enregistrement refusé : {e}")),
        }
    }

    /// Crée une interface vide et l'ouvre.
    pub fn creer(&mut self, id: &str) {
        let Some(p) = &self.projet else { return };
        let nom = id.rsplit('/').next().unwrap_or(id).replace(['_', '-'], " ");
        match p.creer(id, &nom) {
            Ok(i) => {
                self.relister();
                self.remplacer(Some(id.to_string()), i);
                self.info(format!("« {id} » créée."));
            }
            Err(e) => self.echec(e),
        }
    }

    /// Duplique l'interface ouverte (telle qu'enregistrée) sous un autre identifiant.
    pub fn dupliquer_fichier(&mut self, cible: &str) {
        let (Some(p), Some(id)) = (&self.projet, self.ouverte.clone()) else {
            return;
        };
        match p.dupliquer(&id, cible) {
            Ok(()) => {
                self.relister();
                self.info(format!("« {id} » dupliquée en « {cible} »."));
            }
            Err(e) => self.echec(e),
        }
    }

    /// Renomme l'interface ouverte (enregistrée d'abord si modifiée).
    pub fn renommer_fichier(&mut self, cible: &str) {
        if self.modifie {
            self.enregistrer();
            if self.erreur {
                return;
            }
        }
        let (Some(p), Some(id)) = (&self.projet, self.ouverte.clone()) else {
            return;
        };
        match p.renommer(&id, cible) {
            Ok(()) => {
                self.ouverte = Some(cible.to_string());
                self.relister();
                self.info(format!("« {id} » renommée en « {cible} »."));
            }
            Err(e) => self.echec(e),
        }
    }

    /// Met l'interface ouverte à la corbeille.
    pub fn supprimer_fichier(&mut self) {
        let (Some(p), Some(id)) = (&self.projet, self.ouverte.clone()) else {
            return;
        };
        match p.supprimer(&id) {
            Ok(chemin) => {
                self.relister();
                self.remplacer(None, Interface::nouvelle("Nouvelle interface"));
                self.info(format!("« {id} » mise à la corbeille ({}).", chemin.display()));
            }
            Err(e) => self.echec(e),
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // Éléments
    // -----------------------------------------------------------------------------------------------------------

    /// Où poser un nouvel élément : dans le panneau sélectionné, sinon à côté de l'élément sélectionné.
    pub fn parent_pour_ajout(&self) -> Option<IdEntite> {
        let e = self.selection.and_then(|id| self.interface.element(id))?;
        match e.contenu {
            Contenu::Panneau(_) | Contenu::Onglets(_) => Some(e.id),
            _ => e.parent,
        }
    }

    /// Ajoute un élément au centre de son parent et le sélectionne.
    pub fn ajouter(&mut self, mut e: Element, parent: Option<IdEntite>) {
        if self.ouverte.is_none() {
            self.echec("Aucune interface ouverte : créez-en une dans la liste à gauche.");
            return;
        }
        if self.interface.elements.len() >= MAX_ELEMENTS {
            self.echec(format!("Limite de {MAX_ELEMENTS} éléments atteinte."));
            return;
        }
        e.parent = parent;
        e.ancre = [0.5, 0.5];
        // Un panneau posé dans des onglets devient une page : il remplit la zone des pages.
        let dans_onglets = parent
            .and_then(|p| self.interface.element(p))
            .is_some_and(|p| matches!(p.contenu, Contenu::Onglets(_)));
        if dans_onglets && matches!(e.contenu, Contenu::Panneau(_)) {
            e.remplir = Some([0.0; 4]);
        }
        e.nom = self.nom_libre(&e.nom);
        let id = e.id;
        self.info(format!("{} « {} » ajouté.", e.contenu.genre(), e.nom));
        self.interface.elements.push(e);
        self.selection = Some(id);
        self.toucher();
    }

    /// Ajoute une liste défilante : panneau en colonne avec défilement et quelques lignes d'exemple.
    pub fn ajouter_liste(&mut self, parent: Option<IdEntite>) {
        let liste = Element::nouveau(
            "Liste",
            Contenu::Panneau(mcf_ui::Panneau {
                disposition: mcf_ui::Disposition::Colonne,
                defilement: true,
                ecart: 8.0,
                marge_interne: 12.0,
                alignement: mcf_ui::Alignement::Centre,
                ..mcf_ui::Panneau::default()
            }),
        );
        let mut liste = liste;
        liste.taille = [380.0, 320.0];
        let id = liste.id;
        self.ajouter(liste, parent);
        if self.selection != Some(id) {
            return;
        }
        for i in 1..=8 {
            let mut ligne = Element::nouveau(
                format!("Ligne {i}"),
                Contenu::Bouton(mcf_ui::Bouton {
                    texte: format!("Élément {i}"),
                    action: format!("liste.element_{i}"),
                    fond: [0.16, 0.18, 0.22, 1.0],
                    fond_survol: [0.24, 0.27, 0.33, 1.0],
                    fond_appui: [0.12, 0.13, 0.16, 1.0],
                    taille_texte: 22.0,
                    arrondi: 6.0,
                    ..mcf_ui::Bouton::default()
                }),
            );
            ligne.taille = [340.0, 48.0];
            ligne.parent = Some(id);
            ligne.nom = self.nom_libre(&ligne.nom);
            self.interface.elements.push(ligne);
        }
        self.selection = Some(id);
        self.info("Liste défilante ajoutée : remplacez les lignes d'exemple, la molette fait défiler.");
        self.toucher();
    }

    /// Nom pas encore utilisé (« Bouton », « Bouton 2 »…) : le jeu retrouve les éléments par leur nom.
    pub fn nom_libre(&self, base: &str) -> String {
        let pris = |n: &str| self.interface.elements.iter().any(|e| e.nom == n);
        if !pris(base) {
            return base.to_string();
        }
        (2..)
            .map(|i| format!("{base} {i}"))
            .find(|n| !pris(n))
            .unwrap_or_else(|| base.to_string())
    }

    /// Supprime l'élément sélectionné et ses descendants.
    pub fn supprimer_selection(&mut self) {
        let Some(id) = self.selection else { return };
        let retires = self.interface.sous_arbre(id);
        self.interface.elements.retain(|e| !retires.contains(&e.id));
        self.selection = None;
        self.info(format!("{} élément(s) supprimé(s).", retires.len()));
        self.toucher();
    }

    /// Copie l'élément sélectionné (avec ses descendants).
    pub fn copier(&mut self) {
        let Some(id) = self.selection else { return };
        let ids = self.interface.sous_arbre(id);
        self.presse_papiers = self
            .interface
            .elements
            .iter()
            .filter(|e| ids.contains(&e.id))
            .cloned()
            .collect();
        self.info(format!("{} élément(s) copié(s).", ids.len()));
    }

    /// Colle le presse-papiers (nouveaux identifiants) à côté de la sélection, décalé de 16 px.
    pub fn coller(&mut self) {
        if self.presse_papiers.is_empty() || self.ouverte.is_none() {
            return;
        }
        let parent = self.parent_pour_ajout();
        let copie = self.presse_papiers.clone();
        self.inserer_copie(copie, parent);
    }

    /// Duplique l'élément sélectionné (avec ses descendants) juste après lui, décalé de 16 px.
    pub fn dupliquer_selection(&mut self) {
        let Some(id) = self.selection else { return };
        let Some(parent) = self.interface.element(id).map(|e| e.parent) else {
            return;
        };
        let ids = self.interface.sous_arbre(id);
        let copie: Vec<Element> = self
            .interface
            .elements
            .iter()
            .filter(|e| ids.contains(&e.id))
            .cloned()
            .collect();
        self.inserer_copie(copie, parent);
    }

    fn inserer_copie(&mut self, mut copie: Vec<Element>, parent: Option<IdEntite>) {
        if self.interface.elements.len() + copie.len() > MAX_ELEMENTS {
            self.echec(format!("Limite de {MAX_ELEMENTS} éléments atteinte."));
            return;
        }
        let Some(racine_ancienne) = copie.first().map(|e| e.id) else {
            return;
        };
        let nouveaux: HashMap<IdEntite, IdEntite> =
            copie.iter().map(|e| (e.id, IdEntite::nouveau())).collect();
        for e in &mut copie {
            let ancien = e.id;
            e.id = nouveaux[&ancien];
            if ancien == racine_ancienne {
                e.parent = parent;
                e.nom = self.nom_libre(&e.nom);
                e.position[0] += 16.0;
                e.position[1] += 16.0;
                if let Some(m) = &mut e.remplir {
                    m[0] += 16.0;
                    m[1] += 16.0;
                    m[2] -= 16.0;
                    m[3] -= 16.0;
                }
            } else {
                e.parent = e.parent.and_then(|p| nouveaux.get(&p).copied());
            }
        }
        let n = copie.len();
        let racine = copie[0].id;
        self.interface.elements.extend(copie);
        self.selection = Some(racine);
        self.info(format!("{n} élément(s) collé(s)."));
        self.toucher();
    }

    /// Change le parent d'un élément (refusé vers lui-même ou un descendant). L'élément passe en dernier frère.
    pub fn reparenter(&mut self, id: IdEntite, parent: Option<IdEntite>) -> bool {
        if let Some(p) = parent
            && self.interface.est_ancetre(id, p)
        {
            self.echec("Impossible : un élément ne peut pas entrer dans lui-même ou un de ses enfants.");
            return false;
        }
        let Some(i) = self.interface.index(id) else {
            return false;
        };
        if self.interface.elements[i].parent == parent {
            return false;
        }
        let mut e = self.interface.elements.remove(i);
        e.parent = parent;
        self.interface.elements.push(e);
        self.toucher();
        true
    }

    /// Monte (`-1`) ou descend (`+1`) un élément parmi ses frères (le dernier est dessiné au-dessus).
    pub fn deplacer_parmi_freres(&mut self, id: IdEntite, sens: i32) {
        let Some(e) = self.interface.element(id) else {
            return;
        };
        let parent = e.parent;
        let freres: Vec<usize> = self
            .interface
            .elements
            .iter()
            .enumerate()
            .filter(|(_, e)| e.parent == parent)
            .map(|(i, _)| i)
            .collect();
        let Some(k) = freres.iter().position(|&i| self.interface.elements[i].id == id) else {
            return;
        };
        let cible = k as i32 + sens;
        if cible < 0 || cible as usize >= freres.len() {
            return;
        }
        self.interface.elements.swap(freres[k], freres[cible as usize]);
        self.toucher();
    }

    /// Met un élément au premier plan (dernier de ses frères) ou à l'arrière-plan (premier).
    pub fn premier_plan(&mut self, id: IdEntite, devant: bool) {
        let Some(i) = self.interface.index(id) else { return };
        let e = self.interface.elements.remove(i);
        if devant {
            self.interface.elements.push(e);
        } else {
            let premier = self
                .interface
                .elements
                .iter()
                .position(|x| x.parent == e.parent)
                .unwrap_or(self.interface.elements.len());
            self.interface.elements.insert(premier, e);
        }
        self.toucher();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcf_ui::{Bouton, Panneau, Texte};

    fn doc() -> Document {
        let mut d = Document::nouveau(Err("test".into()));
        d.ouverte = Some("test".into());
        d
    }

    #[test]
    fn ajouter_dupliquer_annuler() {
        let mut d = doc();
        d.ajouter(
            Element::nouveau("Fond", Contenu::Panneau(Panneau::default())),
            None,
        );
        d.valider_geste();
        let fond = d.selection.expect("sélection");
        d.ajouter(
            Element::nouveau("Jouer", Contenu::Bouton(Bouton::default())),
            d.parent_pour_ajout(),
        );
        d.valider_geste();
        assert_eq!(
            d.interface.elements[1].parent,
            Some(fond),
            "ajout dans le panneau sélectionné"
        );
        d.selection = Some(fond);
        d.dupliquer_selection();
        d.valider_geste();
        assert_eq!(d.interface.elements.len(), 4);
        assert_eq!(d.interface.elements[2].nom, "Fond 2");
        assert!(d.interface.valider().is_ok());
        d.annuler();
        assert_eq!(d.interface.elements.len(), 2);
        d.refaire();
        assert_eq!(d.interface.elements.len(), 4);
    }

    #[test]
    fn reparenter_refuse_les_cycles() {
        let mut d = doc();
        d.ajouter(Element::nouveau("A", Contenu::Panneau(Panneau::default())), None);
        let a = d.selection.expect("a");
        d.ajouter(
            Element::nouveau("B", Contenu::Panneau(Panneau::default())),
            Some(a),
        );
        let b = d.selection.expect("b");
        assert!(!d.reparenter(a, Some(b)));
        assert!(!d.reparenter(a, Some(a)));
        assert!(d.reparenter(b, None));
        assert!(d.interface.valider().is_ok());
    }

    #[test]
    fn copier_coller_nouveaux_ids() {
        let mut d = doc();
        d.ajouter(
            Element::nouveau("Panneau", Contenu::Panneau(Panneau::default())),
            None,
        );
        let p = d.selection.expect("p");
        d.ajouter(
            Element::nouveau("Texte", Contenu::Texte(Texte::default())),
            Some(p),
        );
        d.selection = Some(p);
        d.copier();
        d.selection = None;
        d.coller();
        assert_eq!(d.interface.elements.len(), 4);
        assert!(
            d.interface.valider().is_ok(),
            "identifiants uniques, arbre cohérent"
        );
        d.selection = Some(d.interface.elements[1].id);
        d.supprimer_selection();
        d.premier_plan(d.interface.elements[0].id, true);
        d.deplacer_parmi_freres(d.interface.elements[0].id, 1);
        assert!(d.interface.valider().is_ok());
    }
}

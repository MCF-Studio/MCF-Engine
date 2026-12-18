//! Document de l'éditeur de scènes : projet ouvert, scène en cours, sélection, annuler / refaire.
//!
//! Annuler / refaire par **instantanés** de la scène : simple et sûr (une scène est bornée à 20 000 entités).
//! L'interface modifie `scene` directement puis appelle [`Document::toucher`] ; un instantané n'est pris qu'à la fin
//! du geste (souris relâchée, saisie terminée) : un glisser = une seule annulation.

use std::collections::{BTreeMap, HashSet};

use mcf_scene::{Entite, IdEntite, Projet, Scene};

/// Instantanés gardés au plus.
const MAX_HISTORIQUE: usize = 200;
/// Mémoire des instantanés gardés au plus (octets, estimation de [`octets_scene`]) : 200 instantanés d'une scène
/// de 20 000 entités pèseraient plusieurs Gio. Au-delà, les plus anciens partent ; le dernier reste toujours.
const MAX_OCTETS_HISTORIQUE: usize = 512 << 20;

/// Mémoire d'une scène (octets), estimation basse : entités (capacité réservée) et textes. Les paramètres des
/// comportements comptent pour leur taille fixe seulement.
pub fn octets_scene(s: &Scene) -> usize {
    let textes: usize = s
        .entites
        .iter()
        .map(|e| {
            e.nom.len()
                + e.modele.as_ref().map_or(0, String::len)
                + e.instance.as_ref().map_or(0, String::len)
                + e.comportements.capacity() * size_of::<mcf_scene::Comportement>()
        })
        .sum();
    size_of::<Scene>() + s.nom.len() + s.entites.capacity() * size_of::<Entite>() + textes
}

/// Projet et scène ouverts.
pub struct Document {
    /// Projet ouvert (`None` : ouverture refusée).
    pub projet: Option<Projet>,
    /// Scènes du projet (identifiants triés).
    pub liste: Vec<String>,
    /// Identifiant de la scène ouverte (`None` : scène neuve jamais enregistrée).
    pub ouverte: Option<String>,
    /// La scène éditée.
    pub scene: Scene,
    /// Prefabs instanciés par la scène, lus sur disque.
    pub dependances: BTreeMap<String, Scene>,
    /// Erreur de résolution des prefabs (cycle, absent…).
    pub erreur_dependances: Option<String>,
    /// Entité sélectionnée.
    pub selection: Option<IdEntite>,
    /// Incrémenté à chaque modification de `scene` (la vue 3D se resynchronise).
    pub generation: u64,
    /// Incrémenté quand `dependances` change (les instances sont reconstruites).
    pub generation_dependances: u64,
    /// Modifié depuis le dernier enregistrement.
    pub modifie: bool,
    /// Dernier message de la barre d'état.
    pub message: String,
    /// Le message est une erreur.
    pub erreur: bool,
    passe: Vec<(Scene, Option<IdEntite>)>,
    futur: Vec<(Scene, Option<IdEntite>)>,
    /// État au dernier instantané.
    reference: Scene,
    generation_reference: u64,
}

impl Document {
    /// Document sur un projet (ou sur une erreur d'ouverture).
    pub fn nouveau(projet: Result<Projet, String>) -> Self {
        let (projet, message, erreur) = match projet {
            Ok(p) => {
                let m = format!("Projet {} ouvert.", p.racine().display());
                (Some(p), m, false)
            }
            Err(e) => (None, format!("Projet refusé : {e}"), true),
        };
        let scene = Scene::nouvelle("Nouvelle scène");
        let mut d = Self {
            projet,
            liste: Vec::new(),
            ouverte: None,
            reference: scene.clone(),
            scene,
            dependances: BTreeMap::new(),
            erreur_dependances: None,
            selection: None,
            generation: 1,
            generation_dependances: 1,
            modifie: false,
            message,
            erreur,
            passe: Vec::new(),
            futur: Vec::new(),
            generation_reference: 1,
        };
        d.relister();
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

    /// Relit la liste des scènes du projet.
    pub fn relister(&mut self) {
        if let Some(p) = &self.projet {
            match p.lister() {
                Ok(l) => self.liste = l,
                Err(e) => self.echec(e),
            }
        }
    }

    /// La scène a changé (la vue se resynchronise ; l'instantané viendra à la fin du geste).
    pub fn toucher(&mut self) {
        self.generation += 1;
    }

    /// Prend l'instantané si la scène a changé depuis le dernier. À appeler quand aucun geste n'est en cours.
    pub fn valider_geste(&mut self) {
        if self.generation == self.generation_reference {
            return;
        }
        self.generation_reference = self.generation;
        if self.scene == self.reference {
            return;
        }
        let avant = std::mem::replace(&mut self.reference, self.scene.clone());
        self.passe.push((avant, self.selection));
        self.futur.clear();
        self.borner(MAX_OCTETS_HISTORIQUE);
        self.modifie = true;
        // Un prefab ajouté, retiré ou changé : relire les dépendances.
        if self
            .passe
            .last()
            .is_some_and(|(s, _)| s.dependances() != self.scene.dependances())
        {
            self.recharger_dependances();
        }
    }

    /// Oublie les instantanés les plus anciens au-delà de [`MAX_HISTORIQUE`] ou de `octets_max` (le dernier reste).
    fn borner(&mut self, octets_max: usize) {
        let mut octets: usize = self.passe.iter().map(|(s, _)| octets_scene(s)).sum();
        let mut retires = 0;
        while self.passe.len() - retires > 1
            && (self.passe.len() - retires > MAX_HISTORIQUE || octets > octets_max)
        {
            octets -= octets_scene(&self.passe[retires].0);
            retires += 1;
        }
        self.passe.drain(..retires);
    }

    /// Poids de l'historique pour le journal de santé : (instantanés passés, futurs, octets estimés).
    pub fn bilan_historique(&self) -> (usize, usize, usize) {
        let octets = self
            .passe
            .iter()
            .chain(&self.futur)
            .map(|(s, _)| octets_scene(s))
            .sum();
        (self.passe.len(), self.futur.len(), octets)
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
        if let Some((s, sel)) = self.passe.pop() {
            let courant = std::mem::replace(&mut self.scene, s);
            self.futur.push((courant, self.selection));
            self.apres_historique(sel);
        }
    }

    /// Refait la dernière modification annulée.
    pub fn refaire(&mut self) {
        self.valider_geste();
        if let Some((s, sel)) = self.futur.pop() {
            let courant = std::mem::replace(&mut self.scene, s);
            self.passe.push((courant, self.selection));
            self.apres_historique(sel);
        }
    }

    fn apres_historique(&mut self, selection: Option<IdEntite>) {
        let deps_changent = self.reference.dependances() != self.scene.dependances();
        self.reference = self.scene.clone();
        self.generation += 1;
        self.generation_reference = self.generation;
        self.selection = selection.filter(|id| self.scene.index(*id).is_some());
        self.modifie = true;
        if deps_changent {
            self.recharger_dependances();
        }
    }

    /// Remplace tout (ouverture) : historique vidé.
    fn remplacer(&mut self, id: Option<String>, scene: Scene) {
        self.ouverte = id;
        self.reference = scene.clone();
        self.scene = scene;
        self.passe.clear();
        self.futur.clear();
        self.selection = None;
        self.generation += 1;
        self.generation_reference = self.generation;
        self.modifie = false;
        self.recharger_dependances();
    }

    /// Relit les prefabs depuis le disque.
    pub fn recharger_dependances(&mut self) {
        self.generation_dependances += 1;
        let Some(p) = &self.projet else {
            return;
        };
        match p.dependances(&self.scene, self.ouverte.as_deref()) {
            Ok(d) => {
                self.dependances = d;
                self.erreur_dependances = None;
            }
            Err(e) => {
                self.dependances.clear();
                self.erreur_dependances = Some(e);
            }
        }
    }

    /// Ouvre une scène du projet (les modifications en cours sont perdues : l'appelant a demandé confirmation).
    pub fn ouvrir(&mut self, id: &str) {
        let Some(p) = &self.projet else { return };
        match p.lire(id) {
            Ok(s) => {
                let n = s.entites.len();
                self.remplacer(Some(id.to_owned()), s);
                self.info(format!("Scène « {id} » ouverte ({n} entités)."));
            }
            Err(e) => self.echec(e),
        }
    }

    /// Crée une scène vide dans le projet et l'ouvre.
    pub fn creer(&mut self, id: &str) {
        let Some(p) = &self.projet else { return };
        let nom = id.rsplit('/').next().unwrap_or(id).replace('_', " ");
        match p.creer(id, &nom) {
            Ok(s) => {
                self.relister();
                self.remplacer(Some(id.to_owned()), s);
                self.info(format!("Scène « {id} » créée."));
            }
            Err(e) => self.echec(e),
        }
    }

    /// Enregistre la scène ouverte (validation stricte avant écriture).
    pub fn enregistrer(&mut self) -> bool {
        self.valider_geste();
        let (Some(p), Some(id)) = (&self.projet, self.ouverte.clone()) else {
            self.echec("Aucune scène ouverte : créez-en une dans la liste des scènes.");
            return false;
        };
        match p.ecrire(&id, &self.scene) {
            Ok(()) => {
                self.modifie = false;
                self.relister();
                self.info(format!(
                    "Scène « {id} » enregistrée ({} entités).",
                    self.scene.entites.len()
                ));
                true
            }
            Err(e) => {
                self.echec(format!("Enregistrement refusé : {e}"));
                false
            }
        }
    }

    /// Renomme la scène ouverte (références mises à jour dans le projet).
    pub fn renommer(&mut self, nouveau: &str) {
        let (Some(p), Some(ancien)) = (&self.projet, self.ouverte.clone()) else {
            return;
        };
        if self.modifie {
            self.echec("Enregistrez d'abord la scène (Ctrl+S) avant de la renommer.");
            return;
        }
        match p.renommer(&ancien, nouveau) {
            Ok(maj) => {
                self.ouverte = Some(nouveau.to_owned());
                self.relister();
                self.recharger_dependances();
                if maj.is_empty() {
                    self.info(format!("« {ancien} » renommée en « {nouveau} »."));
                } else {
                    self.info(format!(
                        "« {ancien} » renommée en « {nouveau} » ; instances mises à jour dans : {}.",
                        maj.join(", ")
                    ));
                }
            }
            Err(e) => self.echec(e),
        }
    }

    /// Duplique la scène ouverte (telle qu'enregistrée) et ouvre la copie.
    pub fn dupliquer(&mut self, cible: &str) {
        let (Some(p), Some(source)) = (&self.projet, self.ouverte.clone()) else {
            return;
        };
        if self.modifie {
            self.echec("Enregistrez d'abord la scène (Ctrl+S) avant de la dupliquer.");
            return;
        }
        match p.dupliquer(&source, cible) {
            Ok(()) => {
                self.relister();
                self.ouvrir(cible);
                self.info(format!("« {source} » dupliquée en « {cible} »."));
            }
            Err(e) => self.echec(e),
        }
    }

    /// Met la scène ouverte à la corbeille du projet.
    pub fn supprimer(&mut self) {
        let (Some(p), Some(id)) = (&self.projet, self.ouverte.clone()) else {
            return;
        };
        match p.supprimer(&id) {
            Ok(chemin) => {
                self.relister();
                self.remplacer(None, Scene::nouvelle("Nouvelle scène"));
                self.info(format!(
                    "« {id} » déplacée dans la corbeille : {}",
                    chemin.display()
                ));
            }
            Err(e) => self.echec(e),
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // Opérations sur les entités (chacune suivie de `toucher`).
    // -----------------------------------------------------------------------------------------------------------

    /// Entité sélectionnée, modifiable.
    pub fn selection_mut(&mut self) -> Option<&mut Entite> {
        let i = self.scene.index(self.selection?)?;
        self.scene.entites.get_mut(i)
    }

    /// Ajoute une entité (sélectionnée ensuite).
    pub fn ajouter(&mut self, e: Entite) {
        self.selection = Some(e.id);
        self.scene.entites.push(e);
        self.toucher();
    }

    /// Identifiants de `id` et de tous ses descendants.
    pub fn sous_arbre(&self, id: IdEntite) -> HashSet<IdEntite> {
        let mut ids = HashSet::from([id]);
        // Liste plate : on répète jusqu'à stabilité (profondeur bornée par le nombre d'entités).
        loop {
            let avant = ids.len();
            for e in &self.scene.entites {
                if e.parent.is_some_and(|p| ids.contains(&p)) {
                    ids.insert(e.id);
                }
            }
            if ids.len() == avant {
                return ids;
            }
        }
    }

    /// Supprime l'entité sélectionnée et ses descendants.
    pub fn supprimer_selection(&mut self) {
        let Some(id) = self.selection else { return };
        let ids = self.sous_arbre(id);
        self.scene.entites.retain(|e| !ids.contains(&e.id));
        self.selection = None;
        self.toucher();
        self.info(format!("{} entité(s) supprimée(s).", ids.len()));
    }

    /// Duplique l'entité sélectionnée et ses descendants (nouveaux identifiants), juste après l'original.
    pub fn dupliquer_selection(&mut self) {
        let Some(id) = self.selection else { return };
        let ids = self.sous_arbre(id);
        let mut correspondance = BTreeMap::new();
        let copies: Vec<Entite> = self
            .scene
            .entites
            .iter()
            .filter(|e| ids.contains(&e.id))
            .map(|e| {
                let mut c = e.clone();
                c.id = IdEntite::nouveau();
                correspondance.insert(e.id, c.id);
                c
            })
            .collect();
        let Some(nouvelle_racine) = correspondance.get(&id).copied() else {
            return;
        };
        let copies: Vec<Entite> = copies
            .into_iter()
            .map(|mut c| {
                if let Some(p) = c.parent.and_then(|p| correspondance.get(&p)) {
                    c.parent = Some(*p);
                }
                if c.id == nouvelle_racine && c.nom.chars().count() + 8 <= mcf_scene::format::MAX_NOM {
                    c.nom = format!("{} (copie)", c.nom);
                }
                c
            })
            .collect();
        let pos = self.scene.index(id).map_or(self.scene.entites.len(), |i| i + 1);
        self.scene.entites.splice(pos..pos, copies);
        self.selection = Some(nouvelle_racine);
        self.toucher();
    }

    /// Change le parent de `id` (`None` : racine). Refuse de mettre une entité sous elle-même ou sous un descendant.
    /// L'entité passe en dernière position parmi ses nouveaux frères.
    pub fn reparenter(&mut self, id: IdEntite, parent: Option<IdEntite>) -> bool {
        if let Some(p) = parent
            && self.scene.est_ancetre(id, p)
        {
            self.echec(
                "Impossible : une entité ne peut pas être placée sous elle-même ou sous un descendant.",
            );
            return false;
        }
        let Some(i) = self.scene.index(id) else {
            return false;
        };
        if self.scene.entites[i].parent == parent {
            return false;
        }
        let mut e = self.scene.entites.remove(i);
        e.parent = parent;
        self.scene.entites.push(e);
        self.toucher();
        true
    }

    /// Déplace `id` d'un cran parmi ses frères (`-1` : vers le haut, `1` : vers le bas).
    pub fn deplacer_parmi_freres(&mut self, id: IdEntite, sens: i32) {
        let Some(i) = self.scene.index(id) else { return };
        let parent = self.scene.entites[i].parent;
        let freres: Vec<usize> = (0..self.scene.entites.len())
            .filter(|j| self.scene.entites[*j].parent == parent)
            .collect();
        let Some(k) = freres.iter().position(|j| *j == i) else {
            return;
        };
        let cible = k as i32 + sens;
        if cible < 0 || cible as usize >= freres.len() {
            return;
        }
        self.scene.entites.swap(i, freres[cible as usize]);
        self.toucher();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Document {
        Document::nouveau(Err("pas de projet (test)".into()))
    }

    #[test]
    fn historique_borne_en_octets_garde_le_dernier() {
        let mut d = doc();
        for k in 0..6 {
            let mut s = Scene::nouvelle("t");
            s.entites = (0..100).map(|_| Entite::nouvelle(format!("e{k}"))).collect();
            d.passe.push((s, None));
        }
        let une = octets_scene(&d.passe[0].0);
        assert!(une >= 100 * size_of::<Entite>(), "{une}");
        d.borner(3 * une);
        assert_eq!(d.bilan_historique(), (3, 0, 3 * une));
        assert_eq!(d.passe[0].0.entites[0].nom, "e3", "les plus anciens partent");
        d.borner(0);
        assert_eq!(d.passe.len(), 1, "le dernier reste");
    }

    #[test]
    fn annuler_refaire_un_geste_par_instantane() {
        let mut d = doc();
        let a = Entite::nouvelle("A");
        let id = a.id;
        d.ajouter(a);
        d.valider_geste();
        // Un « glisser » : plusieurs modifications, un seul instantané.
        for x in 1..=10 {
            d.selection_mut().expect("sélection").position[0] = x as f32;
            d.toucher();
        }
        d.valider_geste();
        assert_eq!(d.scene.entites[0].position[0], 10.0);
        d.annuler();
        assert_eq!(d.scene.entites[0].position[0], 0.0);
        d.annuler();
        assert!(d.scene.entites.is_empty());
        assert!(!d.peut_annuler());
        d.refaire();
        d.refaire();
        assert_eq!(d.scene.entites[0].position[0], 10.0);
        assert_eq!(d.selection, Some(id));
        assert!(d.modifie);
    }

    #[test]
    fn reparenter_refuse_les_boucles_et_supprimer_prend_le_sous_arbre() {
        let mut d = doc();
        let a = Entite::nouvelle("A");
        let mut b = Entite::nouvelle("B");
        b.parent = Some(a.id);
        let mut c = Entite::nouvelle("C");
        c.parent = Some(b.id);
        let (ia, ib, ic) = (a.id, b.id, c.id);
        d.scene.entites = vec![a, b, c];
        assert!(!d.reparenter(ia, Some(ic)), "A sous son petit-enfant : refusé");
        assert!(d.reparenter(ic, None));
        assert!(d.scene.valider().is_ok());
        assert!(d.reparenter(ic, Some(ia)));
        d.selection = Some(ia);
        d.dupliquer_selection();
        assert_eq!(d.scene.entites.len(), 6);
        assert!(
            d.scene.valider().is_ok(),
            "copie : nouveaux identifiants, parents remappés"
        );
        let copie = d.selection.expect("copie sélectionnée");
        assert_ne!(copie, ia);
        assert_eq!(d.sous_arbre(copie).len(), 3);
        d.selection = Some(ia);
        d.supprimer_selection();
        assert_eq!(d.scene.entites.len(), 3);
        assert!(d.scene.index(ib).is_none() && d.scene.index(ic).is_none());
        assert!(d.scene.valider().is_ok());
    }
}

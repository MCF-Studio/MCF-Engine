//! Panneau « Contrôle » de la carte (lot S4 b, `mcf/docs/controle-carte.md`) : liste les problèmes trouvés par
//! `mcf_carte::controle` pour la vue du Plan, la sélection ou la carte entière. Un clic sur une ligne place les
//! caméras sur le problème et sélectionne l'élément visé. Aucune correction automatique.
//!
//! Le contrôle se lance au bouton, jamais à chaque image. Le rapport garde les révisions de la carte : une
//! modification le marque « périmé » sans le recalculer.

use bevy::prelude::*;
use bevy_egui::egui;
use mcf_carte::controle::{self, Cible, Constat, Gravite, Portee, Rapport, Regle};
use mcf_carte::{Carte, Id, Revisions};
use mcf_geo::P2;

use super::bibliotheque::Catalogue as Bibliotheque;
use super::camera::{Orbite, Vue, VuePlan, rect_de};
use super::modeles::Catalogue;
use super::{Edition, Projet, Selection, ZoneVues};
use crate::theme;

/// Lignes affichées au plus (le rapport en garde jusqu'à [`controle::CONSTATS_MAX`]).
const LIGNES_MAX: usize = 500;
/// Écart vertical au sol au-delà duquel un objet ou un bâtiment est signalé (m).
const ECART_SOL_M: f64 = 0.5;

/// Centre de la boîte d'un polygone (défini même si le polygone est invalide ou vide).
fn repere(poly: &[P2]) -> P2 {
    let (mut a, mut b) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in poly {
        a = [a[0].min(p[0]), a[1].min(p[1])];
        b = [b[0].max(p[0]), b[1].max(p[1])];
    }
    if poly.is_empty() {
        return [0.0, 0.0];
    }
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

/// Texte d'un écart vertical.
fn ecart(decalage: f64) -> String {
    let sens = if decalage < 0.0 {
        "sous le terrain"
    } else {
        "au-dessus du terrain"
    };
    format!("{sens} de {:.2} m (décalage vertical)", decalage.abs())
}

/// Règles qui demandent les catalogues de l'éditeur (S4 c) : objet ou bâtiment hors sol, asset absent,
/// avertissements des fondations. Seuls les éléments que `garder` accepte (position) sont examinés.
fn regles_editeur(
    carte: &mut Carte,
    catalogue: &Catalogue,
    biblio: &Bibliotheque,
    garder: impl Fn(P2) -> bool,
) -> Vec<Constat> {
    let mut sortie = Vec::new();
    let mut fondes = Vec::new();
    let mut constat = |gravite, regle, cible, point, message| {
        sortie.push(Constat {
            gravite,
            regle,
            cible,
            point,
            message,
        })
    };
    for (id, b) in &carte.batiments {
        let point = repere(&b.empreinte);
        if !garder(point) {
            continue;
        }
        let cible = Cible::Batiment(*id);
        if b.decalage_y_m.abs() > ECART_SOL_M {
            let m = format!("Bâtiment {id} {}.", ecart(b.decalage_y_m));
            constat(Gravite::Avertissement, Regle::HorsSol, cible, point, m);
        }
        if let Some(m) = &b.modele {
            if catalogue.fiche(&m.fiche).is_none() {
                let t = format!("Bâtiment {id} : fiche « {} » hors du catalogue.", m.fiche);
                constat(Gravite::Erreur, Regle::AssetAbsent, cible, point, t);
            } else if !catalogue.disponibles.contains(&m.fiche) {
                let t = format!("Bâtiment {id} : fichier du modèle « {} » manquant.", m.fiche);
                constat(Gravite::Erreur, Regle::AssetAbsent, cible, point, t);
            }
            if b.fondation.is_some() {
                fondes.push((*id, point));
            }
        }
    }
    let bibliotheque = biblio.biblio.as_ref();
    for (id, o) in &carte.decor {
        if !garder(o.position) {
            continue;
        }
        let cible = Cible::Objet(*id);
        if o.decalage_y_m.abs() > ECART_SOL_M {
            let m = format!("Objet « {} » {}.", o.modele, ecart(o.decalage_y_m));
            constat(Gravite::Avertissement, Regle::HorsSol, cible, o.position, m);
        }
        // Bibliothèque absente ou refusée : déjà signalée par l'éditeur, pas un constat par objet.
        if bibliotheque.is_some_and(|b| b.chercher_id(&o.modele).is_none()) {
            let m = format!("Objet « {} » hors de la bibliothèque.", o.modele);
            constat(Gravite::Erreur, Regle::AssetAbsent, cible, o.position, m);
        }
    }
    for (id, point) in fondes {
        let f = super::fondations::bilan(carte, &[id], catalogue);
        for (n, texte) in [
            (f.coupees, "trop haut sur ce relief (jupe coupée)"),
            (
                f.dessus_incomplets,
                "dessus de fondation incomplet (empreinte dégénérée)",
            ),
            (f.escaliers_coupes, "escalier coupé"),
            (f.rampes_coupees, "rampe de garage coupée"),
            (f.rampes_amont, "garage côté amont sans couloir creusé"),
        ] {
            if n > 0 {
                sortie.push(Constat {
                    gravite: Gravite::Avertissement,
                    regle: Regle::Fondations,
                    cible: Cible::Batiment(id),
                    point,
                    message: format!("Bâtiment {id} : {texte}."),
                });
            }
        }
    }
    sortie
}

/// Où contrôler (choix du panneau).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PorteeChoisie {
    /// Partie visible du Plan.
    #[default]
    Vue,
    /// Éléments sélectionnés.
    Selection,
    /// Toute la carte.
    Carte,
}

impl PorteeChoisie {
    fn nom(self) -> &'static str {
        match self {
            Self::Vue => "Vue",
            Self::Selection => "Sélection",
            Self::Carte => "Carte entière",
        }
    }
}

/// État du panneau.
#[derive(Resource, Default)]
pub struct PanneauControle {
    /// Portée du prochain contrôle.
    pub portee: PorteeChoisie,
    /// Dernier rapport, avec les révisions de la carte à son calcul et sa durée (ms).
    pub dernier: Option<(Rapport, Revisions, f32, PorteeChoisie)>,
}

/// Boîte `[min, max]` (x, z) visible dans le Plan.
fn boite_vue(plan: &VuePlan, zone: &ZoneVues, edition: &Edition) -> mcf_carte::grille::Boite {
    let taille = rect_de(Vue::Plan, zone.rect, edition.disposition).map_or(zone.rect.size(), |r| r.size())
        * plan.m_par_px
        * 0.5;
    let (c, t) = (plan.centre.as_dvec2(), taille.as_dvec2());
    [[c.x - t.x, c.y - t.y], [c.x + t.x, c.y + t.y]]
}

/// Nœuds aux bouts du tronçon sélectionné (vide sinon).
fn noeuds_selectionnes(selection: &Selection, carte: &mcf_carte::Carte) -> Vec<Id> {
    match selection {
        Selection::Troncon(t) => carte
            .reseau
            .troncons
            .get(t)
            .map_or(Vec::new(), |t| vec![t.de, t.vers]),
        _ => Vec::new(),
    }
}

/// Le constat vise-t-il un élément sélectionné (`noeuds` : [`noeuds_selectionnes`]) ?
fn dans_selection(c: &Constat, selection: &Selection, noeuds: &[Id]) -> bool {
    match (c.cible, selection) {
        (Cible::Batiment(id), Selection::Batiments(ids)) => ids.contains(&id),
        (Cible::Zone(id), Selection::Quartier(q)) => id == *q,
        (Cible::Objet(id), Selection::Objets(ids)) => ids.contains(&id),
        (Cible::Noeud(id), _) => noeuds.contains(&id),
        _ => false,
    }
}

/// Tronçon qui part d'un nœud (le premier), pour sélectionner une route non raccordée.
fn troncon_du_noeud(carte: &mcf_carte::Carte, noeud: Id) -> Option<Id> {
    carte
        .reseau
        .troncons
        .iter()
        .find(|(_, t)| t.de == noeud || t.vers == noeud)
        .map(|(id, _)| *id)
}

/// Lance le contrôle dans la portée choisie.
fn lancer(etat: &mut PanneauControle, projet: &mut Projet, edition: &Edition, contexte: &Contexte) {
    let debut = std::time::Instant::now();
    let portee = etat.portee;
    let selection = edition.selection.clone();
    let noeuds = noeuds_selectionnes(&selection, &projet.carte);
    let carte = &mut projet.carte;
    let rapport = match portee {
        PorteeChoisie::Carte => {
            let autres = regles_editeur(carte, contexte.catalogue, contexte.biblio, |_| true);
            controle::controler_si(carte, autres, |_| true)
        }
        PorteeChoisie::Vue => {
            let p = Portee::Boite(boite_vue(contexte.plan, contexte.zone, edition));
            let autres = regles_editeur(carte, contexte.catalogue, contexte.biblio, |x| p.contient(x));
            controle::controler_si(carte, autres, |c| p.contient(c.point))
        }
        PorteeChoisie::Selection => {
            // Seuls les éléments sélectionnés sont examinés par les règles de l'éditeur (fondations : coûteuses).
            let (bats, objs) = match &selection {
                Selection::Batiments(ids) => (ids.clone(), Vec::new()),
                Selection::Objets(ids) => (Vec::new(), ids.clone()),
                _ => (Vec::new(), Vec::new()),
            };
            let points: Vec<P2> = bats
                .iter()
                .filter_map(|id| carte.batiments.get(id).map(|b| repere(&b.empreinte)))
                .chain(
                    objs.iter()
                        .filter_map(|id| carte.decor.get(id).map(|o| o.position)),
                )
                .collect();
            let autres = regles_editeur(carte, contexte.catalogue, contexte.biblio, |x| {
                points.contains(&x)
            });
            controle::controler_si(carte, autres, |c| dans_selection(c, &selection, &noeuds))
        }
    };
    let ms = debut.elapsed().as_secs_f32() * 1000.0;
    info!(
        target: "mcf_editor::mesure_controle",
        "Contrôle ({}) : {} constat(s), {:.1} ms.",
        portee.nom(),
        rapport.total,
        ms
    );
    etat.dernier = Some((rapport, projet.carte.revisions, ms, portee));
}

/// Ressources de l'éditeur lues par le contrôle.
pub struct Contexte<'a> {
    /// Catalogue des bâtiments modélisés.
    pub catalogue: &'a Catalogue,
    /// Bibliothèque des objets.
    pub biblio: &'a Bibliotheque,
    /// Vue du Plan.
    pub plan: &'a VuePlan,
    /// Zone des vues.
    pub zone: &'a ZoneVues,
}

/// Marque le nœud `id` « impasse voulue », en une étape d'historique (annulable).
fn marquer_impasse(projet: &mut Projet, id: Id) -> Result<(), String> {
    projet.carte.modifier("Impasse voulue", |tx| {
        let n = tx.reseau().noeuds.get_mut(&id).ok_or("nœud introuvable")?;
        n.impasse_voulue = true;
        Ok(())
    })
}

/// Place les caméras sur le constat et sélectionne sa cible.
fn aller_a(c: &Constat, projet: &mut Projet, edition: &mut Edition, plan: &mut VuePlan, orbite: &mut Orbite) {
    let p = c.point;
    let h = if projet.carte.manifeste.contient(p) {
        projet.carte.derive().terrain.hauteur(p)
    } else {
        0.0
    };
    orbite.cible = Vec3::new(p[0] as f32, h as f32, p[1] as f32);
    orbite.elevation = 0.0;
    orbite.distance = orbite.distance.min(150.0);
    plan.centre = Vec2::new(p[0] as f32, p[1] as f32);
    plan.m_par_px = plan.m_par_px.min(0.5);
    edition.selection = match c.cible {
        Cible::Batiment(id) => Selection::Batiments(vec![id]),
        Cible::Zone(id) => Selection::Quartier(id),
        Cible::Objet(id) => Selection::Objets(vec![id]),
        Cible::Noeud(id) => troncon_du_noeud(&projet.carte, id).map_or(Selection::Rien, Selection::Troncon),
    };
}

fn couleur(g: Gravite) -> egui::Color32 {
    match g {
        Gravite::Erreur => theme::couleur::ERREUR,
        Gravite::Avertissement => theme::couleur::ATTENTION,
        Gravite::Info => theme::couleur::INFO,
    }
}

/// Contenu du panneau (section repliable de l'inspecteur).
pub fn panneau(
    ui: &mut egui::Ui,
    etat: &mut PanneauControle,
    projet: &mut Projet,
    edition: &mut Edition,
    plan: &mut VuePlan,
    orbite: &mut Orbite,
    zone: &ZoneVues,
    catalogue: &Catalogue,
    biblio: &Bibliotheque,
) {
    ui.horizontal(|ui| {
        for p in [PorteeChoisie::Vue, PorteeChoisie::Selection, PorteeChoisie::Carte] {
            ui.selectable_value(&mut etat.portee, p, p.nom());
        }
    });
    if ui
        .button("Contrôler")
        .on_hover_text("Liste les problèmes de la portée choisie. Rien n'est corrigé.")
        .clicked()
    {
        let contexte = Contexte {
            catalogue,
            biblio,
            plan,
            zone,
        };
        lancer(etat, projet, edition, &contexte);
    }
    let Some((rapport, revisions, ms, portee)) = &etat.dernier else {
        theme::astuce(ui, "Choisir une portée puis « Contrôler ».");
        return;
    };
    if *revisions != projet.carte.revisions {
        ui.label(
            egui::RichText::new("Périmé : la carte a changé depuis ce contrôle.")
                .small()
                .color(theme::couleur::ATTENTION),
        );
    }
    ui.label(
        egui::RichText::new(format!(
            "{} : {} erreur(s), {} avertissement(s){} — {:.0} ms",
            portee.nom(),
            rapport.nombre(Gravite::Erreur),
            rapport.nombre(Gravite::Avertissement),
            if rapport.total > rapport.constats.len() {
                format!(" ; {} au total, {} gardés", rapport.total, rapport.constats.len())
            } else {
                String::new()
            },
            ms
        ))
        .small()
        .color(theme::couleur::TEXTE_DOUX),
    );
    if rapport.constats.is_empty() {
        theme::astuce(ui, "Aucun problème trouvé.");
        return;
    }
    let mut vise = None;
    let mut impasse = None;
    for (i, c) in rapport.constats.iter().take(LIGNES_MAX).enumerate() {
        let texte = egui::RichText::new(format!("● {} — {}", c.regle.nom(), c.message)).small();
        let r = ui.add(
            egui::Label::new(texte.color(couleur(c.gravite)))
                .truncate()
                .sense(egui::Sense::click()),
        );
        let route = matches!((c.regle, c.cible), (Regle::RouteNonRaccordee, Cible::Noeud(_)));
        let bulle = if route {
            format!("{}\nClic droit : impasse voulue (annulable, Ctrl+Z).", c.message)
        } else {
            c.message.clone()
        };
        let r = r.on_hover_text(bulle);
        if r.clicked() {
            vise = Some(i);
        }
        if route
            && r.secondary_clicked()
            && let Cible::Noeud(id) = c.cible
        {
            impasse = Some(id);
        }
    }
    if let Some(id) = impasse {
        match marquer_impasse(projet, id) {
            Ok(()) => projet.info("Impasse voulue : ce nœud n'est plus signalé (Ctrl+Z pour annuler)."),
            Err(e) => projet.info(format!("Impasse voulue impossible : {e}")),
        }
    }
    if rapport.constats.len() > LIGNES_MAX {
        theme::astuce(
            ui,
            format!(
                "{} lignes de plus : réduire la portée.",
                rapport.constats.len() - LIGNES_MAX
            ),
        );
    }
    if let Some(i) = vise {
        let c = rapport.constats[i].clone();
        aller_a(&c, projet, edition, plan, orbite);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batiment_hors_sol_et_portee() {
        let mut carte = mcf_carte::carte_de_test::construire().expect("carte de test");
        let (cat, biblio) = (Catalogue::default(), Bibliotheque::default());
        let avant = regles_editeur(&mut carte, &cat, &biblio, |_| true);
        let id = *carte.batiments.keys().next().expect("un bâtiment");
        carte.batiments.get_mut(&id).expect("bâtiment").decalage_y_m = -1.2;
        let apres = regles_editeur(&mut carte, &cat, &biblio, |_| true);
        let hors_sol: Vec<_> = apres.iter().filter(|c| c.regle == Regle::HorsSol).collect();
        assert_eq!(
            hors_sol.len(),
            avant.iter().filter(|c| c.regle == Regle::HorsSol).count() + 1
        );
        assert!(
            hors_sol
                .iter()
                .any(|c| c.cible == Cible::Batiment(id) && c.message.contains("sous le terrain de 1.20 m"))
        );
        // Hors de la portée : pas examiné.
        assert!(regles_editeur(&mut carte, &cat, &biblio, |_| false).is_empty());
        // 0,5 m ou moins : rien.
        carte.batiments.get_mut(&id).expect("bâtiment").decalage_y_m = 0.5;
        let r = regles_editeur(&mut carte, &cat, &biblio, |_| true);
        assert!(
            !r.iter()
                .any(|c| c.cible == Cible::Batiment(id) && c.regle == Regle::HorsSol)
        );
    }

    #[test]
    fn impasse_voulue_annulable() {
        let carte = mcf_carte::carte_de_test::construire().expect("carte de test");
        let mut projet = Projet {
            carte,
            message: String::new(),
            erreur: false,
            nouvelles: Vec::new(),
        };
        let id = *projet.carte.reseau.noeuds.keys().next().expect("un nœud");
        marquer_impasse(&mut projet, id).expect("marqué");
        assert!(projet.carte.reseau.noeuds[&id].impasse_voulue);
        assert!(projet.carte.annuler().is_some());
        assert!(!projet.carte.reseau.noeuds[&id].impasse_voulue);
        assert!(marquer_impasse(&mut projet, Id::nouveau()).is_err());
    }

    #[test]
    fn selection_d_un_noeud_par_son_troncon() {
        let carte = mcf_carte::carte_de_test::construire().expect("carte de test");
        let (tid, t) = carte.reseau.troncons.iter().next().expect("un tronçon");
        let c = Constat {
            gravite: Gravite::Avertissement,
            regle: controle::Regle::RouteNonRaccordee,
            cible: Cible::Noeud(t.de),
            point: [0.0, 0.0],
            message: String::new(),
        };
        let sel = Selection::Troncon(*tid);
        assert!(dans_selection(&c, &sel, &noeuds_selectionnes(&sel, &carte)));
        assert!(!dans_selection(
            &c,
            &Selection::Rien,
            &noeuds_selectionnes(&Selection::Rien, &carte)
        ));
        assert!(troncon_du_noeud(&carte, t.de).is_some());
    }
}

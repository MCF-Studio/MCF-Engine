//! Poids des cibles : chaque `MorphWeights` sous une [`Apparence`] (corps, vêtements, cheveux…) est lié une fois
//! à la définition par **nom de cible**, puis reçoit les poids courants à chaque image.
//!
//! Les cibles du maillage absentes de `apparence.json` (ex. `Clignement`) ne sont pas touchées : l'animation
//! les garde. Un maillage sans aucune cible de la définition est lié sans effet.

use crate::{Apparence, racine_apparence};
use bevy::mesh::morph::MorphWeights;
use bevy::prelude::*;

/// Préfixes des cibles que chaque vêtement doit porter (contrat § 2 : carrure et proportions).
pub const PREFIXES_OBLIGATOIRES_VETEMENT: [&str; 3] = ["muscle_", "gras_", "proportions_"];

/// Lien entre un `MorphWeights` et l'[`Apparence`] de son personnage.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct CiblesLiees {
    /// Entité qui porte l'[`Apparence`] (`None` : aucune au-dessus au moment du lien).
    pub racine: Option<Entity>,
    /// Pour chaque cible de la définition : indice du poids dans ce maillage.
    pub index: Vec<Option<u16>>,
}

/// Construit la table « cible de la définition → indice dans le maillage ».
pub fn table_index(cibles: &[String], noms_maillage: &[String]) -> Vec<Option<u16>> {
    cibles
        .iter()
        .map(|c| {
            noms_maillage
                .iter()
                .position(|n| n == c)
                .and_then(|i| u16::try_from(i).ok())
        })
        .collect()
}

/// Cibles obligatoires absentes d'un maillage qui porte déjà au moins une cible de la définition.
pub fn cibles_manquantes<'a>(cibles: &'a [String], index: &[Option<u16>]) -> Vec<&'a str> {
    if index.iter().all(Option::is_none) {
        return Vec::new();
    }
    cibles
        .iter()
        .zip(index)
        .filter(|(c, i)| i.is_none() && PREFIXES_OBLIGATOIRES_VETEMENT.iter().any(|p| c.starts_with(p)))
        .map(|(c, _)| c.as_str())
        .collect()
}

pub(crate) fn lier_maillages(
    mut commandes: Commands,
    a_lier: Query<(Entity, &MorphWeights, Option<&Name>), Without<CiblesLiees>>,
    sans_racine: Query<(Entity, &CiblesLiees)>,
    nouvelles: Query<(), Added<Apparence>>,
    parents: Query<&ChildOf>,
    marques: Query<(), With<Apparence>>,
    apparences: Query<&Apparence>,
    maillages: Option<Res<Assets<Mesh>>>,
) {
    // Une Apparence posée après la scène : les maillages déjà vus sans racine sont liés de nouveau.
    if !nouvelles.is_empty() {
        for (e, l) in &sans_racine {
            if l.racine.is_none() {
                commandes.entity(e).remove::<CiblesLiees>();
            }
        }
    }
    for (e, mw, nom) in &a_lier {
        let Some(racine) = racine_apparence(&parents, &marques, e) else {
            commandes.entity(e).insert(CiblesLiees {
                racine: None,
                index: Vec::new(),
            });
            continue;
        };
        let Ok(apparence) = apparences.get(racine) else {
            continue;
        };
        // Noms des cibles : sur le premier maillage (primitive) piloté par ces poids. Maillage pas encore
        // chargé : nouvel essai à l'image suivante.
        let Some(maillage) = mw.first_mesh().and_then(|h| maillages.as_ref()?.get(h)) else {
            continue;
        };
        let noms = match maillage.try_morph_target_names() {
            Ok(Some(n)) => n.to_vec(),
            Ok(None) => Vec::new(),
            Err(err) => {
                warn!("apparence : noms des cibles illisibles ({err}) : maillage ignoré");
                Vec::new()
            }
        };
        let cibles: Vec<String> = apparence
            .definition()
            .cibles
            .iter()
            .map(|c| c.nom.clone())
            .collect();
        let index = table_index(&cibles, &noms);
        let manquantes = cibles_manquantes(&cibles, &index);
        if !manquantes.is_empty() {
            warn!(
                "apparence : défaut de livraison, cibles absentes de {:?} : {:?}",
                nom.map(Name::as_str).unwrap_or("?"),
                manquantes
            );
        }
        commandes.entity(e).insert(CiblesLiees {
            racine: Some(racine),
            index,
        });
    }
}

pub(crate) fn ecrire_poids(
    mut maillages: Query<(&CiblesLiees, &mut MorphWeights)>,
    apparences: Query<&Apparence>,
) {
    for (lien, mut mw) in &mut maillages {
        let Some(a) = lien.racine.and_then(|r| apparences.get(r).ok()) else {
            continue;
        };
        // Écriture sans marquer le changement, puis marquage seulement si une valeur a changé (pas de
        // ré-envoi au GPU pour rien).
        let poids = mw.bypass_change_detection().weights_mut();
        let mut change = false;
        for (&i, &v) in lien.index.iter().zip(a.poids_courants()) {
            if let Some(p) = i.and_then(|i| poids.get_mut(usize::from(i)))
                && *p != v
            {
                *p = v;
                change = true;
            }
        }
        if change {
            mw.set_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DefinitionApparence, McfApparencePlugin};
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::PrimitiveTopology;
    use std::sync::Arc;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_owned()).collect()
    }

    #[test]
    fn table_et_manquantes() {
        let cibles = s(&["muscle_plus", "gras_plus", "visage_nez"]);
        let idx = table_index(&cibles, &s(&["Clignement", "gras_plus", "muscle_plus"]));
        assert_eq!(idx, vec![Some(2), Some(1), None]);
        assert!(
            cibles_manquantes(&cibles, &idx).is_empty(),
            "visage_ n'est pas obligatoire"
        );
        let idx = table_index(&cibles, &s(&["muscle_plus"]));
        assert_eq!(cibles_manquantes(&cibles, &idx), vec!["gras_plus"]);
        let idx = table_index(&cibles, &s(&["Clignement"]));
        assert!(
            cibles_manquantes(&cibles, &idx).is_empty(),
            "maillage hors contrat (cils)"
        );
    }

    fn maillage(noms: &[&str]) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_morph_target_names(s(noms))
    }

    /// Corps + vêtement enfants d'une même Apparence : les deux reçoivent les poids par nom, la cible du
    /// maillage hors définition (`Clignement`) n'est pas touchée.
    #[test]
    fn propage_au_corps_et_au_vetement() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            McfApparencePlugin,
        ));
        app.init_asset::<Mesh>();
        let def = Arc::new(
            DefinitionApparence::lire(
                br#"{"version":1,"cibles":[{"nom":"muscle_plus"},{"nom":"gras_plus"}]}"#,
            )
            .expect("valide"),
        );
        let mut a = Apparence::new(def);
        a.poser_poids("muscle_plus", 0.7).expect("connue");
        a.poser_poids("gras_plus", 0.3).expect("connue");
        a.sans_transition();
        let (corps, veste) = {
            let mut m = app.world_mut().resource_mut::<Assets<Mesh>>();
            (
                m.add(maillage(&["Clignement", "muscle_plus", "gras_plus"])),
                m.add(maillage(&["gras_plus", "muscle_plus"])),
            )
        };
        let racine = app.world_mut().spawn((a, Transform::default())).id();
        let e_corps = app
            .world_mut()
            .spawn((
                MorphWeights::new(vec![0.9, 0.0, 0.0], Some(corps)).expect("poids"),
                ChildOf(racine),
            ))
            .id();
        let e_veste = app
            .world_mut()
            .spawn((
                MorphWeights::new(vec![0.0, 0.0], Some(veste)).expect("poids"),
                ChildOf(racine),
            ))
            .id();
        app.update();
        app.update();
        let w = |e| {
            app.world()
                .get::<MorphWeights>(e)
                .expect("poids")
                .weights()
                .to_vec()
        };
        assert_eq!(w(e_corps), vec![0.9, 0.7, 0.3]);
        assert_eq!(w(e_veste), vec![0.3, 0.7]);
    }
}

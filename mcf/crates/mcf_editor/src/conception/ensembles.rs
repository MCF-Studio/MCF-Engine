//! Ensembles d'objets (spec `mcf/docs/ensembles-carte.md`), étape E1 : conversion pure entre un prefab de
//! `mcf_scene` et des objets de décor de la carte.
//!
//! - [`scene_depuis_objets`] : une sélection d'objets de décor devient une scène (origine au centre de la
//!   sélection, Y = décalage au-dessus du sol). Écrite ensuite dans `<projet>/scenes/ensembles/` (E2).
//! - [`objets_depuis_scene`] : un ensemble est déplié en objets de décor ordinaires, posés à `origine` et tournés
//!   de `cap_deg` (E4). Les prefabs imbriqués sont dépliés ; lumières et caméras sans modèle sont comptées et
//!   ignorées ; une entité masquée est sautée avec ses enfants.
//!
//! Le prefab est une donnée non fiable (fichier modifiable à la main) : profondeur d'imbrication, nombre d'objets
//! et échelle sont bornés ici. Les bornes de la carte (`ObjetDecor::valider`) s'appliquent à la pose.
//!
//! Orientation : la même que la carte, `Ry(cap) · Rx(tangage) · Rz(roulis)` (`mcf_monde::rendu::bati::rotation`).

// Branché sur l'interface aux étapes E2 (enregistrer) et E4 (poser).
#![cfg_attr(not(test), allow(dead_code))]

use std::collections::{BTreeMap, HashMap};

use bevy::math::{EulerRot, Quat, Vec3};
use mcf_carte::ObjetDecor;
use mcf_geo::P2;
use mcf_scene::{Entite, IdEntite, Scene};

/// Objets au plus dans un ensemble posé (spec, « Menaces »).
pub const MAX_OBJETS_POSE: usize = 2_000;
/// Profondeur maximale d'imbrication des prefabs (garde contre un cycle que la validation n'aurait pas vu).
const PROFONDEUR_MAX: usize = 16;
/// Écart toléré entre les trois axes d'une échelle « uniforme ».
const TOLERANCE_ECHELLE: f32 = 1e-4;

/// Scène d'un ensemble à partir d'objets de décor : une entité par objet, à plat (sans hiérarchie). Origine au
/// centre du rectangle qui contient les positions des objets.
pub fn scene_depuis_objets(nom: &str, objets: &[ObjetDecor]) -> Result<Scene, String> {
    if objets.is_empty() {
        return Err("Ensemble vide : sélectionner au moins un objet de décor.".into());
    }
    if objets.len() > MAX_OBJETS_POSE {
        return Err(format!(
            "Ensemble trop grand : {} objets (au plus {MAX_OBJETS_POSE}).",
            objets.len()
        ));
    }
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for o in objets {
        let [x, z] = o.position;
        min = [min[0].min(x), min[1].min(z)];
        max = [max[0].max(x), max[1].max(z)];
    }
    let centre = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let mut scene = Scene::nouvelle(nom);
    for o in objets {
        let mut e = Entite::nouvelle(o.modele.clone());
        e.position = [
            (o.position[0] - centre[0]) as f32,
            o.decalage_y_m as f32,
            (o.position[1] - centre[1]) as f32,
        ];
        e.rotation = mcf_monde::rendu::bati::rotation(o.cap_deg, o.tangage_deg, o.roulis_deg).to_array();
        e.echelle = [o.echelle as f32; 3];
        e.modele = Some(o.modele.clone());
        scene.entites.push(e);
    }
    Ok(scene)
}

/// Résultat du dépliage d'un ensemble.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Depliage {
    /// Objets de décor à poser (positions dans le repère de la carte, décalage au-dessus du sol).
    pub objets: Vec<ObjetDecor>,
    /// Entités ignorées : lumière ou caméra sans modèle.
    pub ignorees: usize,
}

/// Transformation d'un nœud dans le repère de la pose : translation, rotation, échelle uniforme.
#[derive(Debug, Clone, Copy)]
struct Repere {
    t: Vec3,
    r: Quat,
    s: f32,
}

impl Repere {
    /// Repère d'un enfant de transformation locale `e`.
    fn enfant(self, e: &Entite) -> Result<Self, String> {
        let [sx, sy, sz] = e.echelle;
        if !((sx - sy).abs() <= TOLERANCE_ECHELLE && (sx - sz).abs() <= TOLERANCE_ECHELLE && sx > 0.0) {
            return Err(format!(
                "« {} » : échelle non uniforme ou nulle ({sx}, {sy}, {sz}), refusée sur la carte.",
                e.nom
            ));
        }
        let local = Quat::from_array(e.rotation);
        if !local.is_finite() || local.length_squared() < 1e-6 {
            return Err(format!("« {} » : rotation invalide.", e.nom));
        }
        Ok(Self {
            t: self.t + self.r * (Vec3::from_array(e.position) * self.s),
            r: (self.r * local.normalize()).normalize(),
            s: self.s * sx,
        })
    }
}

/// Déplie l'ensemble `scene` en objets de décor posés à `origine` (repère de la carte), tournés de `cap_deg`
/// autour de +Y. `prefabs` : scènes du projet instanciées par l'ensemble (identifiant → scène).
pub fn objets_depuis_scene(
    scene: &Scene,
    prefabs: &BTreeMap<String, Scene>,
    origine: P2,
    cap_deg: f64,
) -> Result<Depliage, String> {
    let pose = Repere {
        t: Vec3::new(origine[0] as f32, 0.0, origine[1] as f32),
        r: Quat::from_rotation_y((cap_deg as f32).to_radians()),
        s: 1.0,
    };
    let mut d = Depliage::default();
    deplier(scene, prefabs, pose, 0, &mut d)?;
    Ok(d)
}

fn deplier(
    scene: &Scene,
    prefabs: &BTreeMap<String, Scene>,
    repere: Repere,
    profondeur: usize,
    d: &mut Depliage,
) -> Result<(), String> {
    if profondeur > PROFONDEUR_MAX {
        return Err(format!(
            "Prefabs imbriqués sur plus de {PROFONDEUR_MAX} niveaux (boucle ?)."
        ));
    }
    let mut enfants: HashMap<Option<IdEntite>, Vec<&Entite>> = HashMap::new();
    for e in &scene.entites {
        enfants.entry(e.parent).or_default().push(e);
    }
    // Parcours en profondeur, sans récursion sur la hiérarchie (une scène peut avoir 20 000 entités).
    let mut pile: Vec<(&Entite, Repere)> = enfants
        .get(&None)
        .into_iter()
        .flatten()
        .rev()
        .map(|e| (*e, repere))
        .collect();
    let mut vues = 0usize;
    while let Some((e, parent)) = pile.pop() {
        vues += 1;
        if vues > scene.entites.len() {
            return Err("Hiérarchie de la scène en boucle.".into());
        }
        if !e.visible {
            continue;
        }
        let r = parent.enfant(e)?;
        if let Some(modele) = &e.modele {
            d.objets.push(objet(modele, r));
            if d.objets.len() > MAX_OBJETS_POSE {
                return Err(format!("Ensemble trop grand : plus de {MAX_OBJETS_POSE} objets."));
            }
        } else if e.lumiere.is_some() || e.camera.is_some() {
            d.ignorees += 1;
        }
        if let Some(id) = &e.instance {
            let prefab = prefabs
                .get(id)
                .ok_or_else(|| format!("Prefab « {id} » introuvable (instancié par « {} »).", e.nom))?;
            deplier(prefab, prefabs, r, profondeur + 1, d)?;
        }
        if let Some(fils) = enfants.get(&Some(e.id)) {
            pile.extend(fils.iter().rev().map(|f| (*f, r)));
        }
    }
    Ok(())
}

/// Objet de décor au repère `r` (dans celui de la carte).
fn objet(modele: &str, r: Repere) -> ObjetDecor {
    let (cap, tangage, roulis) = r.r.to_euler(EulerRot::YXZ);
    let deg = |a: f32| f64::from(a.to_degrees());
    ObjetDecor {
        modele: modele.to_owned(),
        position: [f64::from(r.t.x), f64::from(r.t.z)],
        cap_deg: deg(cap).rem_euclid(360.0),
        echelle: f64::from(r.s),
        decalage_y_m: f64::from(r.t.y),
        tangage_deg: deg(tangage),
        roulis_deg: deg(roulis),
        verrou: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn objet_test(modele: &str, x: f64, z: f64, cap: f64) -> ObjetDecor {
        ObjetDecor {
            modele: modele.into(),
            position: [x, z],
            cap_deg: cap,
            echelle: 1.0,
            decalage_y_m: 0.0,
            tangage_deg: 0.0,
            roulis_deg: 0.0,
            verrou: false,
        }
    }

    fn proches(a: &ObjetDecor, b: &ObjetDecor) -> bool {
        let angle = |x: f64, y: f64| {
            let d = (x - y).rem_euclid(360.0);
            d.min(360.0 - d) < 1e-2
        };
        a.modele == b.modele
            && (a.position[0] - b.position[0]).abs() < 1e-3
            && (a.position[1] - b.position[1]).abs() < 1e-3
            && (a.decalage_y_m - b.decalage_y_m).abs() < 1e-3
            && (a.echelle - b.echelle).abs() < 1e-4
            && angle(a.cap_deg, b.cap_deg)
            && angle(a.tangage_deg, b.tangage_deg)
            && angle(a.roulis_deg, b.roulis_deg)
    }

    #[test]
    fn aller_retour_sans_rotation_de_pose() {
        let mut penche = objet_test("parasol", 104.0, 52.0, 300.0);
        penche.tangage_deg = 12.0;
        penche.roulis_deg = -7.0;
        penche.decalage_y_m = 0.4;
        penche.echelle = 1.5;
        let objets = vec![
            objet_test("table", 100.0, 50.0, 0.0),
            objet_test("chaise", 101.0, 50.5, 90.0),
            penche,
        ];
        let scene = scene_depuis_objets("terrasse", &objets).expect("scène");
        assert_eq!(scene.entites.len(), 3);
        assert!(scene.valider().is_ok());
        // Centre du rectangle des positions : (102 ; 51).
        let d = objets_depuis_scene(&scene, &BTreeMap::new(), [102.0, 51.0], 0.0).expect("dépliage");
        assert_eq!(d.ignorees, 0);
        for (a, b) in d.objets.iter().zip(&objets) {
            assert!(proches(a, b), "{a:?}\n{b:?}");
        }
    }

    #[test]
    fn pose_tournee_d_un_quart_de_tour() {
        let scene = scene_depuis_objets(
            "e",
            &[objet_test("a", -1.0, 0.0, 0.0), objet_test("b", 1.0, 0.0, 10.0)],
        )
        .expect("scène");
        let d = objets_depuis_scene(&scene, &BTreeMap::new(), [500.0, 500.0], 90.0).expect("dépliage");
        // Main droite autour de +Y : +X tourne vers −Z.
        assert!(
            proches(&d.objets[1], &objet_test("b", 500.0, 499.0, 100.0)),
            "{:?}",
            d.objets[1]
        );
        assert!(
            proches(&d.objets[0], &objet_test("a", 500.0, 501.0, 90.0)),
            "{:?}",
            d.objets[0]
        );
    }

    #[test]
    fn prefab_imbrique_hierarchie_et_entites_ignorees() {
        // Prefab « banc » : un modèle à 1 m sur +X.
        let mut banc = Scene::nouvelle("banc");
        let mut assise = Entite::nouvelle("assise");
        assise.position = [1.0, 0.0, 0.0];
        assise.modele = Some("banc_bois".into());
        banc.entites.push(assise);
        // Ensemble : un groupe à (10, 0, 0), échelle 2, qui instancie le banc ; une caméra ; un objet masqué.
        let mut scene = Scene::nouvelle("place");
        let mut groupe = Entite::nouvelle("groupe");
        groupe.position = [10.0, 0.0, 0.0];
        groupe.echelle = [2.0; 3];
        let mut instance = Entite::nouvelle("banc 1");
        instance.parent = Some(groupe.id);
        instance.instance = Some("banc".into());
        let mut camera = Entite::nouvelle("caméra");
        camera.camera = Some(mcf_scene::CameraScene::default());
        let mut cache = Entite::nouvelle("caché");
        cache.visible = false;
        cache.modele = Some("poubelle".into());
        scene.entites = vec![groupe, instance, camera, cache];
        let prefabs = BTreeMap::from([("banc".to_string(), banc)]);
        let d = objets_depuis_scene(&scene, &prefabs, [0.0, 0.0], 0.0).expect("dépliage");
        assert_eq!(d.ignorees, 1, "la caméra");
        assert_eq!(d.objets.len(), 1, "l'objet masqué est sauté");
        let mut attendu = objet_test("banc_bois", 12.0, 0.0, 0.0);
        attendu.echelle = 2.0;
        assert!(proches(&d.objets[0], &attendu), "{:?}", d.objets[0]);
    }

    #[test]
    fn donnees_hors_bornes_refusees() {
        let vide = BTreeMap::new();
        assert!(scene_depuis_objets("x", &[]).is_err());
        let trop: Vec<_> = (0..=MAX_OBJETS_POSE)
            .map(|k| objet_test("a", k as f64, 0.0, 0.0))
            .collect();
        assert!(scene_depuis_objets("x", &trop).is_err());
        // Échelle non uniforme.
        let mut s = Scene::nouvelle("x");
        let mut e = Entite::nouvelle("étiré");
        e.modele = Some("a".into());
        e.echelle = [1.0, 2.0, 1.0];
        s.entites.push(e);
        assert!(objets_depuis_scene(&s, &vide, [0.0, 0.0], 0.0).is_err());
        // Prefab absent, prefab qui s'instancie lui-même.
        let mut boucle = Scene::nouvelle("boucle");
        let mut i = Entite::nouvelle("moi");
        i.instance = Some("boucle".into());
        boucle.entites.push(i);
        assert!(
            objets_depuis_scene(&boucle, &vide, [0.0, 0.0], 0.0).is_err(),
            "absent"
        );
        let prefabs = BTreeMap::from([("boucle".to_string(), boucle.clone())]);
        assert!(
            objets_depuis_scene(&boucle, &prefabs, [0.0, 0.0], 0.0).is_err(),
            "boucle"
        );
    }
}

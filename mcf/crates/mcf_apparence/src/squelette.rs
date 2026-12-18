//! Squelette paramétrique : décalages d'os de `apparence.json` ajoutés à la pose animée, et hanches compensées
//! pour que le pied d'appui garde sa hauteur d'origine (pieds au sol).
//!
//! La taille n'est pas ici : c'est l'échelle uniforme de l'entité visuelle ([`crate::Apparence`]). Son origine
//! est au sol, donc les pieds restent au sol à toute taille.
//!
//! **Pose animée et décalage.** L'animation réécrit `Transform::translation` des os qu'elle pilote, pas des
//! autres. Pour chaque os décalé, la valeur écrite à l'image précédente est gardée : si l'os la porte encore,
//! l'animation ne l'a pas touché et la base = valeur − décalage appliqué ; sinon la base = valeur lue. Le
//! décalage ne s'accumule donc jamais.
//!
//! **Pieds au sol.** À chaque image, la hauteur des deux pieds dans le repère de l'entité visuelle est calculée
//! avec et sans décalages ; les hanches bougent de la différence des plus bas. Le pied d'appui reste où
//! l'animation le met. L'IK de `mcf_anim` (sol en pente, marches) passe après et voit le squelette final.

use crate::Apparence;
use bevy::prelude::*;

/// Nombre maximal d'images passées à chercher les os (scène pas encore chargée) avant d'abandonner.
pub const ESSAIS_LIEN_MAX: u32 = 600;
/// Nombre maximal d'entités parcourues sous une apparence pour trouver les os.
const PARCOURS_MAX: usize = 20_000;
/// Profondeur maximale d'une remontée de hiérarchie.
const PROFONDEUR_MAX: usize = 128;

/// Os décalé d'un personnage.
#[derive(Debug, Clone, PartialEq)]
pub struct OsDecale {
    /// Entité de l'os.
    pub entite: Entity,
    /// Nom du nœud (clé dans `apparence.json`).
    pub nom: String,
    /// Translation écrite à l'image précédente.
    ecrit: Option<Vec3>,
    /// Décalage contenu dans cette translation.
    applique: Vec3,
}

/// Os liés d'un personnage (posé sur l'entité de l'[`Apparence`]).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct OsLies {
    /// Hanches (toujours en tête de [`Self::os`] quand le squelette est actif).
    pub hanches: Option<Entity>,
    /// Pieds gauche et droit.
    pub pieds: Option<[Entity; 2]>,
    /// Os décalés ; vide = aucun travail sur le squelette.
    pub os: Vec<OsDecale>,
}

/// Compteur d'essais de lien (scène pas encore chargée).
#[derive(Component, Debug, Default)]
pub(crate) struct EssaisLien(u32);

fn trouver(
    racine: Entity,
    enfants: &Query<&Children>,
    noms: &Query<&Name>,
    voulus: &[&str],
) -> Vec<Option<Entity>> {
    let mut trouves = vec![None; voulus.len()];
    let mut pile = vec![racine];
    let mut vus = 0;
    while let Some(e) = pile.pop() {
        vus += 1;
        if vus > PARCOURS_MAX {
            break;
        }
        // Un même nom peut occuper plusieurs places (un pied décalé est aussi un pied) : toutes sont remplies.
        if let Ok(n) = noms.get(e) {
            for (i, v) in voulus.iter().enumerate() {
                if *v == n.as_str() && trouves[i].is_none() {
                    trouves[i] = Some(e);
                }
            }
        }
        if let Ok(c) = enfants.get(e) {
            pile.extend(c.iter());
        }
    }
    trouves
}

pub(crate) fn lier_os(
    mut commandes: Commands,
    mut a_lier: Query<(Entity, &Apparence, Option<&mut EssaisLien>), Without<OsLies>>,
    enfants: Query<&Children>,
    noms: Query<&Name>,
) {
    for (racine, a, essais) in &mut a_lier {
        let def = a.definition();
        let decales = def.os_decales();
        if decales.is_empty() {
            commandes.entity(racine).insert(OsLies {
                hanches: None,
                pieds: None,
                os: Vec::new(),
            });
            continue;
        }
        let mut voulus: Vec<&str> = vec![&def.os_hanches, &def.os_pieds[0], &def.os_pieds[1]];
        voulus.extend(decales.iter().copied().filter(|n| *n != def.os_hanches));
        let t = trouver(racine, &enfants, &noms, &voulus);
        let (Some(h), Some(g), Some(d)) = (t[0], t[1], t[2]) else {
            let n = essais.map_or(0, |mut e| {
                e.0 += 1;
                e.0
            });
            if n == 0 {
                commandes.entity(racine).insert(EssaisLien(1));
            } else if n >= ESSAIS_LIEN_MAX {
                warn!(
                    "apparence : hanches ou pieds introuvables ({}, {:?}) : squelette paramétrique désactivé",
                    def.os_hanches, def.os_pieds
                );
                commandes.entity(racine).insert(OsLies {
                    hanches: None,
                    pieds: None,
                    os: Vec::new(),
                });
            }
            continue;
        };
        let mut os = vec![OsDecale {
            entite: h,
            nom: def.os_hanches.clone(),
            ecrit: None,
            applique: Vec3::ZERO,
        }];
        for (i, nom) in voulus.iter().enumerate().skip(3) {
            match t[i] {
                Some(e) => os.push(OsDecale {
                    entite: e,
                    nom: (*nom).to_owned(),
                    ecrit: None,
                    applique: Vec3::ZERO,
                }),
                None => warn!("apparence : os décalé introuvable : {nom} (ignoré)"),
            }
        }
        commandes.entity(racine).remove::<EssaisLien>().insert(OsLies {
            hanches: Some(h),
            pieds: Some([g, d]),
            os,
        });
    }
}

/// Pose de `e` dans le repère de `racine` (exclue), avec des translations remplacées pour certains os.
fn pose_dans_racine(
    transforms: &Query<(&mut Transform, Option<&ChildOf>), Without<Apparence>>,
    e: Entity,
    racine: Entity,
    remplacees: &[(Entity, Vec3)],
) -> Option<Transform> {
    let mut acc = Transform::IDENTITY;
    let mut cur = e;
    for _ in 0..PROFONDEUR_MAX {
        if cur == racine {
            return Some(acc);
        }
        let (t, parent) = transforms.get(cur).ok()?;
        let mut t = *t;
        if let Some((_, v)) = remplacees.iter().find(|(o, _)| *o == cur) {
            t.translation = *v;
        }
        acc = t.mul_transform(acc);
        cur = parent?.parent();
    }
    None
}

/// Translation locale (repère du parent des hanches) qui monte les hanches de `dy` dans le repère racine.
pub fn delta_local_hanches(parent_dans_racine: &Transform, dy: f32) -> Vec3 {
    let s = parent_dans_racine.scale;
    if s.x.abs() < 1e-6 || s.y.abs() < 1e-6 || s.z.abs() < 1e-6 {
        return Vec3::ZERO;
    }
    (parent_dans_racine.rotation.inverse() * Vec3::new(0.0, dy, 0.0)) / s
}

pub(crate) fn appliquer_squelette(
    mut persos: Query<(Entity, &Apparence, &mut OsLies)>,
    mut transforms: Query<(&mut Transform, Option<&ChildOf>), Without<Apparence>>,
) {
    for (racine, a, mut lies) in &mut persos {
        let (Some(hanches), Some(pieds)) = (lies.hanches, lies.pieds) else {
            continue;
        };
        if lies.os.is_empty() {
            continue;
        }
        let def = a.definition();
        let poids = a.poids_courants();
        // 1. Base animée et décalage voulu de chaque os.
        let mut bases = Vec::with_capacity(lies.os.len());
        let mut avec = Vec::with_capacity(lies.os.len());
        for o in &lies.os {
            let Ok((t, _)) = transforms.get(o.entite) else {
                bases.clear();
                break;
            };
            let cur = t.translation;
            let base = if o.ecrit == Some(cur) {
                cur - o.applique
            } else {
                cur
            };
            bases.push((o.entite, base));
            avec.push((o.entite, base + def.decalage_os(&o.nom, poids)));
        }
        if bases.len() != lies.os.len() {
            continue;
        }
        // 2. Hauteur du pied d'appui sans et avec décalages.
        let bas = |remp: &[(Entity, Vec3)]| -> Option<f32> {
            let g = pose_dans_racine(&transforms, pieds[0], racine, remp)?
                .translation
                .y;
            let d = pose_dans_racine(&transforms, pieds[1], racine, remp)?
                .translation
                .y;
            Some(g.min(d))
        };
        let (Some(sans), Some(avec_y)) = (bas(&bases), bas(&avec)) else {
            continue;
        };
        let dy = sans - avec_y;
        // 3. Compensation exprimée dans le repère du parent des hanches.
        let parent = transforms
            .get(hanches)
            .ok()
            .and_then(|(_, p)| p.map(ChildOf::parent));
        let repere_parent = match parent {
            Some(p) if p == racine => Some(Transform::IDENTITY),
            Some(p) => pose_dans_racine(&transforms, p, racine, &avec),
            None => None,
        };
        let Some(repere_parent) = repere_parent else {
            continue;
        };
        let compensation = delta_local_hanches(&repere_parent, dy);
        // 4. Écriture.
        for (i, o) in lies.os.iter_mut().enumerate() {
            let mut v = avec[i].1;
            if o.entite == hanches {
                v += compensation;
            }
            if let Ok((mut t, _)) = transforms.get_mut(o.entite) {
                if t.translation != v {
                    t.translation = v;
                }
                o.ecrit = Some(v);
                o.applique = v - bases[i].1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DefinitionApparence, McfApparencePlugin};
    use std::sync::Arc;

    #[test]
    fn delta_local_tourne_et_echelonne() {
        let p = Transform::from_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
            .with_scale(Vec3::splat(0.5));
        let d = delta_local_hanches(&p, 0.1);
        // Remonter de 0,1 m dans la racine = +Z local (rotation de −90° autour de X), divisé par l'échelle.
        assert!(
            (p.rotation * (d * p.scale) - Vec3::new(0.0, 0.1, 0.0)).length() < 1e-5,
            "{d}"
        );
        assert_eq!(
            delta_local_hanches(&Transform::from_scale(Vec3::ZERO), 1.0),
            Vec3::ZERO
        );
    }

    /// Jambe simple sous une apparence : la cuisse s'allonge de 4 cm et le tibia de 1 cm (os du pied décalé, qui est
    /// aussi un pied), les pieds restent à leur hauteur, le
    /// décalage ne s'accumule pas sur un os non animé, et suit une « animation » qui réécrit les hanches.
    #[test]
    fn pieds_au_sol_et_pas_d_accumulation() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::transform::TransformPlugin,
            McfApparencePlugin,
        ));
        let def = Arc::new(
            DefinitionApparence::lire(
                br#"{"version":1,"cibles":[{"nom":"proportions_plus"}],
                    "decalages_os":{"proportions_plus":{"Jambe_G":[0,-0.04,0],"Jambe_D":[0,-0.04,0],"Pied_G":[0,-0.01,0],"Pied_D":[0,-0.01,0]}},
                    "os_hanches":"Hanches","os_pieds":["Pied_G","Pied_D"]}"#,
            )
            .expect("valide"),
        );
        let mut a = Apparence::new(def);
        a.poser_poids("proportions_plus", 1.0).expect("connue");
        a.poser_taille(1.08);
        a.sans_transition();
        let monde = app.world_mut();
        let racine = monde.spawn((a, Transform::default())).id();
        let armature = monde.spawn((Transform::default(), ChildOf(racine))).id();
        let hanches = monde
            .spawn((
                Name::new("Hanches"),
                Transform::from_xyz(0.0, 0.9, 0.0),
                ChildOf(armature),
            ))
            .id();
        let mut pieds = Vec::new();
        for (cote, x) in [("G", 0.1), ("D", -0.1)] {
            let cuisse = monde
                .spawn((Transform::from_xyz(x, -0.05, 0.0), ChildOf(hanches)))
                .id();
            let jambe = monde
                .spawn((
                    Name::new(format!("Jambe_{cote}")),
                    Transform::from_xyz(0.0, -0.42, 0.0),
                    ChildOf(cuisse),
                ))
                .id();
            let pied = monde
                .spawn((
                    Name::new(format!("Pied_{cote}")),
                    Transform::from_xyz(0.0, -0.43, 0.0),
                    ChildOf(jambe),
                ))
                .id();
            pieds.push(pied);
        }
        for _ in 0..3 {
            app.update();
        }
        let y_pied = |app: &App, p: Entity| {
            app.world()
                .get::<GlobalTransform>(p)
                .expect("global")
                .translation()
                .y
        };
        // Sans décalage : pied à 0,9 − 0,05 − 0,42 − 0,43 = 0 ; échelle 1,08 autour du sol : toujours 0.
        for &p in &pieds {
            assert!(y_pied(&app, p).abs() < 1e-5, "pied à {}", y_pied(&app, p));
        }
        let h = app
            .world()
            .get::<Transform>(hanches)
            .expect("hanches")
            .translation
            .y;
        assert!((h - 0.95).abs() < 1e-5, "hanches remontées de 4 + 1 cm : {h}");
        // « Animation » : les hanches sont réécrites à 0,85 (accroupi) ; le décalage suit la nouvelle base.
        app.world_mut()
            .get_mut::<Transform>(hanches)
            .expect("hanches")
            .translation
            .y = 0.85;
        app.update();
        let h = app
            .world()
            .get::<Transform>(hanches)
            .expect("hanches")
            .translation
            .y;
        assert!((h - 0.90).abs() < 1e-5, "base animée + 5 cm : {h}");
        let racine_echelle = app.world().get::<Transform>(racine).expect("racine").scale;
        assert_eq!(racine_echelle, Vec3::splat(1.08));
    }
}

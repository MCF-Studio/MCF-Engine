//! Rendu des appareils (feature `rendu`) : rotors qui tournent, nets ou flous selon le régime, feux de navigation,
//! anticollision et phare d'atterrissage, construits depuis le modèle glTF ([`AppareilAuto`]).
//!
//! Convention du modèle (spec `mcf/docs/vol.md` § 9, H-5 de Remember This Life) : origine sous le rotor, au niveau
//! des patins, avant vers −Z ; nœuds `ROTOR_PRINCIPAL`, `ROTOR_QUEUE` (pales nettes) et `ROTOR_PRINCIPAL_FLOU`,
//! `ROTOR_QUEUE_FLOU` (disque flou), origine au moyeu ; feux `FEU_NAV_G`, `FEU_NAV_D`, `FEU_NAV_AR`,
//! `FEU_ANTICOLLISION`, `PHARE_ATTERRISSAGE` (couleur allumée = émissif du modèle) ; lumière du phare sur
//! `SOCK_LUMIERE_ATTERRISSAGE` ; collision `<nom>-col` (cachée).
//!
//! LOD : seul le LOD 0 est affiché (les racines `…_LOD1` à `…_LOD9` sont cachées). Le choix du LOD selon la
//! distance viendra avec le trafic aérien (un seul appareil, proche, dans l'éditeur et la démo).

use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::{AppareilVol, FeuxVol};

/// Régime relatif du rotor au-dessus duquel le disque flou remplace les pales nettes.
pub const SEUIL_FLOU: f32 = 0.45;
/// Période de l'éclat de l'anticollision (s) et durée allumée (s) : 60 éclats par minute.
const ANTICOLLISION_PERIODE_S: f32 = 1.0;
const ANTICOLLISION_ECLAT_S: f32 = 0.12;

/// Pose sur un appareil ([`AppareilVol`]) qui porte aussi son modèle (`WorldAssetRoot`) : dès que le modèle est
/// chargé, ses rotors et ses feux sont reconnus à leur nom (convention du module).
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct AppareilAuto;

/// Rendu de l'appareil construit depuis son modèle.
#[derive(Component, Debug, Clone, Copy)]
pub struct AppareilConstruit;

/// Nœud de rotor du modèle.
#[derive(Component, Debug, Clone, Copy)]
pub struct RotorVisuel {
    /// Appareil dont le régime fait tourner ce rotor.
    pub appareil: Entity,
    /// Rotor de queue (sinon principal).
    pub queue: bool,
    /// Disque flou (sinon pales nettes).
    pub flou: bool,
}

/// Rôle d'un feu d'appareil.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoleFeuVol {
    /// Feux de position (rouge à gauche, vert à droite, blanc à l'arrière).
    Navigation,
    /// Feu à éclats rouge.
    Anticollision,
    /// Phare d'atterrissage.
    Phare,
}

impl RoleFeuVol {
    /// Rôle désigné par un nom de nœud du modèle.
    pub fn du_nom(nom: &str) -> Option<Self> {
        match nom {
            "FEU_NAV_G" | "FEU_NAV_D" | "FEU_NAV_AR" => Some(Self::Navigation),
            "FEU_ANTICOLLISION" => Some(Self::Anticollision),
            "PHARE_ATTERRISSAGE" => Some(Self::Phare),
            _ => None,
        }
    }

    /// Luminance de la surface allumée (cd/m²), de l'ordre de celle d'un feu réel (mêmes ordres de grandeur que
    /// les feux des voitures de `mcf_vehicule`).
    pub fn luminance_cd_m2(self) -> f32 {
        match self {
            Self::Navigation => 5_000.0,
            Self::Anticollision => 40_000.0,
            Self::Phare => 60_000.0,
        }
    }

    /// Feu allumé selon l'état des feux et le temps (s).
    pub fn allume(self, feux: &FeuxVol, t: f32) -> bool {
        match self {
            Self::Navigation => feux.navigation,
            Self::Anticollision => {
                feux.anticollision && t.rem_euclid(ANTICOLLISION_PERIODE_S) < ANTICOLLISION_ECLAT_S
            }
            Self::Phare => feux.phare,
        }
    }
}

/// Maillage d'un feu : rôle et ses deux matériaux (partagés par rôle et matériau d'origine).
#[derive(Component, Debug, Clone)]
pub struct FeuVolVisuel {
    /// Appareil dont les [`FeuxVol`] commandent ce feu.
    pub appareil: Entity,
    /// Rôle du feu.
    pub role: RoleFeuVol,
    allume: Handle<StandardMaterial>,
    eteint: Handle<StandardMaterial>,
    etat: bool,
}

/// Lumière réelle du phare d'atterrissage (spot).
#[derive(Component, Debug, Clone, Copy)]
pub struct PhareVolLumiere {
    /// Appareil dont les [`FeuxVol`] commandent ce phare.
    pub appareil: Entity,
}

/// Matériaux allumé / éteint par (matériau d'origine, rôle).
#[derive(Resource, Default)]
struct MateriauxFeuxVol(HashMap<(AssetId<StandardMaterial>, RoleFeuVol), [Handle<StandardMaterial>; 2]>);

/// Rendu des appareils.
pub struct McfVolRenduPlugin;

impl Plugin for McfVolRenduPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MateriauxFeuxVol>()
            .add_systems(Update, (construire, allumer_feux, tourner_rotors).chain());
    }
}

/// Nœud d'un LOD autre que le premier (`…_LOD1` à `…_LOD9`).
pub fn est_lod_secondaire(nom: &str) -> bool {
    nom.rsplit_once("_LOD")
        .is_some_and(|(_, n)| n.len() == 1 && n.as_bytes()[0].is_ascii_digit() && n != "0")
}

/// Rotor désigné par un nom de nœud : (queue, flou).
pub fn rotor_du_nom(nom: &str) -> Option<(bool, bool)> {
    match nom {
        "ROTOR_PRINCIPAL" => Some((false, false)),
        "ROTOR_PRINCIPAL_FLOU" => Some((false, true)),
        "ROTOR_QUEUE" => Some((true, false)),
        "ROTOR_QUEUE_FLOU" => Some((true, true)),
        _ => None,
    }
}

/// Construit le rendu des appareils dont le modèle est chargé.
#[allow(clippy::type_complexity)]
fn construire(
    mut commandes: Commands,
    appareils: Query<Entity, (With<AppareilVol>, With<AppareilAuto>, Without<AppareilConstruit>)>,
    enfants: Query<&Children>,
    noms: Query<&Name>,
    materiaux_q: Query<&MeshMaterial3d<StandardMaterial>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut cache: ResMut<MateriauxFeuxVol>,
    mut attente: Local<HashMap<Entity, u8>>,
) {
    for racine in &appareils {
        let descendants: Vec<Entity> = enfants.iter_descendants(racine).collect();
        if !descendants
            .iter()
            .any(|e| noms.get(*e).is_ok_and(|n| rotor_du_nom(n).is_some()))
        {
            continue;
        }
        // Deux images de suite prêtes : les primitives des nœuds sont créées.
        let n = attente.entry(racine).or_insert(0);
        *n += 1;
        if *n < 2 {
            continue;
        }
        attente.remove(&racine);
        let mut rotors = 0;
        for e in descendants {
            let Ok(nom) = noms.get(e) else { continue };
            let nom = nom.as_str();
            if nom.ends_with("-col") || est_lod_secondaire(nom) {
                commandes.entity(e).insert(Visibility::Hidden);
                continue;
            }
            if let Some((queue, flou)) = rotor_du_nom(nom) {
                rotors += 1;
                commandes.entity(e).insert((
                    RotorVisuel {
                        appareil: racine,
                        queue,
                        flou,
                    },
                    if flou {
                        Visibility::Hidden
                    } else {
                        Visibility::Inherited
                    },
                ));
                // Le disque flou est presque transparent : il ne projette pas d'ombre (une ombre pleine de 10 m
                // de diamètre au sol est fausse ; les pales nettes gardent la leur).
                if flou {
                    for m in std::iter::once(e).chain(enfants.iter_descendants(e)) {
                        commandes.entity(m).insert(NotShadowCaster);
                    }
                }
                continue;
            }
            if let Some(role) = RoleFeuVol::du_nom(nom) {
                for m in std::iter::once(e).chain(enfants.iter_descendants(e)) {
                    let Ok(origine) = materiaux_q.get(m) else {
                        continue;
                    };
                    let Some([allume, eteint]) = materiaux_feu(&mut cache, &mut materiaux, &origine.0, role)
                    else {
                        warn!("Appareil : matériau du feu « {nom} » introuvable.");
                        continue;
                    };
                    commandes.entity(m).insert((
                        MeshMaterial3d(eteint.clone()),
                        FeuVolVisuel {
                            appareil: racine,
                            role,
                            allume,
                            eteint,
                            etat: false,
                        },
                    ));
                }
                continue;
            }
            if nom == "SOCK_LUMIERE_ATTERRISSAGE" {
                // Le spot éclaire vers −Z du nœud (incliné vers le bas dans le modèle).
                commandes.spawn((
                    PhareVolLumiere { appareil: racine },
                    SpotLight {
                        color: Color::srgb(1.0, 0.96, 0.9),
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::default(),
                    Visibility::Hidden,
                    ChildOf(e),
                ));
            }
        }
        if rotors < 4 {
            warn!(
                "Appareil : {rotors} nœud(s) de rotor sur 4 dans le modèle (nets et flous, principal et queue)."
            );
        }
        commandes.entity(racine).insert(AppareilConstruit);
    }
}

/// Matériaux allumé / éteint d'un feu, tirés de son matériau d'origine (créés une fois, partagés ensuite).
fn materiaux_feu(
    cache: &mut MateriauxFeuxVol,
    materiaux: &mut Assets<StandardMaterial>,
    origine: &Handle<StandardMaterial>,
    role: RoleFeuVol,
) -> Option<[Handle<StandardMaterial>; 2]> {
    if let Some(paire) = cache.0.get(&(origine.id(), role)) {
        return Some(paire.clone());
    }
    let base = materiaux.get(origine)?.clone();
    // Couleur allumée : l'émissif du modèle normalisé (sa valeur n'a pas d'unité physique), à défaut la couleur
    // de base.
    let e = base.emissive;
    let max = e.red.max(e.green).max(e.blue);
    let couleur = if max > 0.0 {
        LinearRgba::rgb(e.red / max, e.green / max, e.blue / max)
    } else {
        base.base_color.to_linear()
    };
    let allume = materiaux.add(StandardMaterial {
        emissive: couleur * role.luminance_cd_m2(),
        ..base.clone()
    });
    let eteint = materiaux.add(StandardMaterial {
        emissive: LinearRgba::BLACK,
        ..base
    });
    let paire = [allume, eteint];
    cache.0.insert((origine.id(), role), paire.clone());
    Some(paire)
}

/// Allume et éteint les feux (échange de matériau seulement quand l'état change) et règle le phare.
fn allumer_feux(
    temps: Res<Time>,
    appareils: Query<&FeuxVol>,
    mut feux: Query<(&mut FeuVolVisuel, &mut MeshMaterial3d<StandardMaterial>)>,
    mut phares: Query<(&PhareVolLumiere, &mut SpotLight, &mut Visibility)>,
) {
    let t = temps.elapsed_secs_wrapped();
    for (mut feu, mut materiau) in &mut feux {
        let Ok(etat) = appareils.get(feu.appareil) else {
            continue;
        };
        let allume = feu.role.allume(etat, t);
        if allume != feu.etat {
            feu.etat = allume;
            materiau.0 = if allume {
                feu.allume.clone()
            } else {
                feu.eteint.clone()
            };
        }
    }
    for (phare, mut spot, mut visible) in &mut phares {
        let Ok(etat) = appareils.get(phare.appareil) else {
            continue;
        };
        if !etat.phare {
            visible.set_if_neq(Visibility::Hidden);
            continue;
        }
        visible.set_if_neq(Visibility::Inherited);
        // Phare de 100 000 cd dans l'axe ; puissance d'une source ponctuelle équivalente (lm) = 4π × cd.
        let intensite = 4.0 * std::f32::consts::PI * 100_000.0;
        if spot.intensity != intensite {
            spot.intensity = intensite;
            spot.range = 250.0;
            spot.outer_angle = 0.26;
            spot.inner_angle = 0.16;
        }
    }
}

/// Tourne les rotors selon le régime simulé ; disque flou au-dessus de [`SEUIL_FLOU`], pales nettes en dessous.
fn tourner_rotors(
    temps: Res<Time>,
    appareils: Query<&AppareilVol>,
    mut rotors: Query<(&RotorVisuel, &mut Transform, &mut Visibility)>,
) {
    let dt = temps.delta_secs();
    for (r, mut t, mut visible) in &mut rotors {
        let Ok(a) = appareils.get(r.appareil) else {
            continue;
        };
        let a = &a.0;
        let flou = a.regime_relatif() > SEUIL_FLOU;
        visible.set_if_neq(if flou == r.flou {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if r.queue {
            t.rotate_local_x(a.omega_rotor * a.fiche.rotor_queue.rapport_regime * dt);
        } else {
            t.rotate_local_y(a.omega_rotor * a.fiche.rotor.sens.signe() * dt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_du_modele() {
        assert!(est_lod_secondaire("Carrosserie_LOD1"));
        assert!(est_lod_secondaire("ROTOR_QUEUE_FLOU_LOD4"));
        assert!(!est_lod_secondaire("Carrosserie"));
        assert!(!est_lod_secondaire("Vitrage_LOD0"));
        assert!(!est_lod_secondaire("X_LOD12"));
        assert_eq!(rotor_du_nom("ROTOR_QUEUE_FLOU"), Some((true, true)));
        assert_eq!(rotor_du_nom("ROTOR_PRINCIPAL_LOD1"), None);
        assert_eq!(RoleFeuVol::du_nom("FEU_NAV_D"), Some(RoleFeuVol::Navigation));
        assert_eq!(RoleFeuVol::du_nom("FEU_NAV_D_LOD2"), None);
    }

    #[test]
    fn eclats_de_l_anticollision() {
        let feux = FeuxVol::default();
        let allumes = (0..1000)
            .filter(|i| RoleFeuVol::Anticollision.allume(&feux, (*i as f32 + 0.5) * 0.01))
            .count();
        // 10 s échantillonnées au milieu de chaque centième : 10 éclats de 0,12 s.
        assert_eq!(allumes, 120);
        let eteints = FeuxVol {
            anticollision: false,
            ..feux
        };
        assert!(!RoleFeuVol::Anticollision.allume(&eteints, 0.05));
    }
}

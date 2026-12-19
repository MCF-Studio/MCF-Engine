//! Lueur de la ville (C-2026-12-19-E10, étape 2, `mcf/docs/ambiance.md` § « Étape 5, partie 2 ») : branchement
//! du bâti de la carte sur [`mcf_ambiance::lueur`], le même pour l'éditeur et le jeu.
//!
//! - [`points_lueur`] : un [`PointBati`] par bâtiment (centre, sol, surface de plancher), fonction pure.
//! - [`McfLueurPlugin`] (jeu, ajouté par [`super::McfBatiPlugin`]) : calcule les zones quand [`MondeCharge`]
//!   change, et pose [`OeilLueur`] sur la caméra qui porte [`super::OeilNature`]. Aucun travail pour le jeu.
//!   Sans `McfAmbiancePlugin`, la ressource reste sans effet.
//! - [`relayer_lueur_nuages`] (étape 2b, éditeur et jeu) : passe aux nuages de `mcf_meteo`
//!   ([`LueurVilleNuages`]) les [`LUEUR_ZONES_MAX`] zones de plus grand poids autour de [`OeilLueur`] et
//!   l'allumage ; la base des nuages au-dessus de la ville s'éclaire.

use bevy::prelude::*;
use mcf_ambiance::lueur::{
    AllumageLueur, COULEUR_LUEUR, OeilLueur, PointBati, RAYON_BORNES_M, ReglagesLueur, ZonesLueur,
    zones_a_dessiner, zones_depuis_bati,
};
use mcf_carte::Batiment;
use mcf_geo::{P2, polygone};
use mcf_meteo::ReglagesNuages;
use mcf_meteo::nuages::{LUEUR_ZONES_MAX, LueurVilleNuages, ZoneLueurNuages};

use super::{MondeCharge, OeilNature};

/// Un point par bâtiment : centre de l'empreinte, altitude du sol donnée par `sol`, surface de plancher (aire de
/// l'empreinte × niveaux). Les nombres faux passent tels quels : [`zones_depuis_bati`] les écarte.
pub fn points_lueur<'a>(
    batiments: impl IntoIterator<Item = &'a Batiment>,
    sol: impl Fn(P2) -> f64,
) -> Vec<PointBati> {
    batiments
        .into_iter()
        .map(|b| {
            let c = b.centre();
            PointBati {
                centre: Vec2::new(c[0] as f32, c[1] as f32),
                sol: sol(c) as f32,
                plancher_m2: (polygone::aire(&b.empreinte) * f64::from(b.niveaux)) as f32,
            }
        })
        .collect()
}

/// Lueur de la ville dans le jeu (voir la doc du module).
pub struct McfLueurPlugin;

impl Plugin for McfLueurPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                zones_du_monde.run_if(resource_exists_and_changed::<MondeCharge>),
                poser_oeil,
                relayer_lueur_nuages,
            ),
        );
    }
}

fn zones_du_monde(mut commandes: Commands, monde: Res<MondeCharge>) {
    let m = &monde.0;
    let zones = zones_depuis_bati(points_lueur(m.batiments().values(), |p| m.hauteur(p)));
    commandes.insert_resource(ZonesLueur { zones });
}

/// Lueur des nuages ([`LueurVilleNuages`]) depuis les zones et l'allumage de la lueur. Refaite quand la caméra
/// ([`OeilLueur`]) bouge de [`ReglagesLueur::pas_camera_m`], ou quand les zones, l'allumage ou les réglages
/// changent. Sans zones, sans allumage ou lueur coupée : ressource vide (aucun coût dans la marche des nuages).
/// Variable d'essai `MCF_LUEUR_NUAGES` : luminance pleine en cd/m² ([`ReglagesNuages::lueur_ville`], nombre fini
/// dans [0, 50]), lue et écrite une fois.
pub fn relayer_lueur_nuages(
    mut commandes: Commands,
    zones: Option<Res<ZonesLueur>>,
    allumage: Option<Res<AllumageLueur>>,
    reglages: Option<Res<ReglagesLueur>>,
    oeil: Query<&GlobalTransform, With<OeilLueur>>,
    lueur: Option<ResMut<LueurVilleNuages>>,
    reglages_nuages: Option<ResMut<ReglagesNuages>>,
    mut camera_vue: Local<Option<Vec3>>,
    mut env_lu: Local<bool>,
) {
    if !*env_lu {
        *env_lu = true;
        if let (Some(l), Some(mut r)) = (luminance_depuis_env(), reglages_nuages) {
            r.lueur_ville = l;
        }
    }
    let Some(mut lueur) = lueur else {
        commandes.init_resource::<LueurVilleNuages>();
        return;
    };
    let (Some(zones), Some(allumage), Some(reglages)) = (zones, allumage, reglages) else {
        return;
    };
    let camera = oeil.iter().next().map(GlobalTransform::translation);
    let change = zones.is_changed() || allumage.is_changed() || reglages.is_changed();
    let bouge = match (*camera_vue, camera) {
        (Some(a), Some(b)) => a.distance(b) >= reglages.pas_camera_m.max(0.0),
        (None, None) => false,
        _ => true,
    };
    if !change && !bouge {
        return;
    }
    *camera_vue = camera;
    let a = if allumage.0.is_finite() {
        allumage.0.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let nouvelle = match camera {
        Some(c) if reglages.actif && a > 0.0 => LueurVilleNuages {
            couleur: Vec3::from_array(COULEUR_LUEUR) * a,
            zones: zones_a_dessiner(&zones.zones, c, LUEUR_ZONES_MAX)
                .into_iter()
                .map(|i| &zones.zones[i])
                .filter(|z| z.centre.is_finite() && z.rayon.is_finite() && z.force.is_finite())
                .map(|z| ZoneLueurNuages {
                    centre: Vec2::new(z.centre.x, z.centre.z),
                    rayon: z.rayon.clamp(RAYON_BORNES_M.0, RAYON_BORNES_M.1),
                    force: z.force.clamp(0.0, 1.0),
                })
                .collect(),
        },
        _ => LueurVilleNuages::default(),
    };
    if *lueur != nouvelle {
        *lueur = nouvelle;
    }
}

fn luminance_depuis_env() -> Option<f32> {
    let v = std::env::var("MCF_LUEUR_NUAGES").ok()?;
    match v.trim().parse::<f32>() {
        Ok(l) if l.is_finite() && (0.0..=50.0).contains(&l) => Some(l),
        _ => {
            warn!("MCF_LUEUR_NUAGES refusée (nombre fini dans [0, 50] attendu)");
            None
        }
    }
}

fn poser_oeil(mut commandes: Commands, nouveaux: Query<Entity, (Added<OeilNature>, Without<OeilLueur>)>) {
    for e in &nouveaux {
        commandes.entity(e).insert(OeilLueur);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plancher_aire_fois_niveaux_et_sol() {
        let mut b: Batiment = serde_json::from_str(
            r#"{"empreinte":[[0,0],[20,0],[20,10],[0,10]],"niveaux":4,"hauteur_niveau_m":3,"famille":"residentiel","origine":"manuel"}"#,
        )
        .expect("bâtiment d'essai");
        let p = points_lueur([&b], |c| c[0] * 0.5);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].plancher_m2, 800.0);
        assert_eq!(p[0].centre, Vec2::new(10.0, 5.0));
        assert_eq!(p[0].sol, 5.0);
        b.niveaux = 0;
        assert_eq!(points_lueur([&b], |_| 0.0)[0].plancher_m2, 0.0);
    }
}

//! Lueur de la ville (C-2026-12-19-E10, étape 2, `mcf/docs/ambiance.md` § « Étape 5, partie 2 ») : branchement
//! du bâti de la carte sur [`mcf_ambiance::lueur`], le même pour l'éditeur et le jeu.
//!
//! - [`points_lueur`] : un [`PointBati`] par bâtiment (centre, sol, surface de plancher), fonction pure.
//! - [`McfLueurPlugin`] (jeu, ajouté par [`super::McfBatiPlugin`]) : calcule les zones quand [`MondeCharge`]
//!   change, et pose [`OeilLueur`] sur la caméra qui porte [`super::OeilNature`]. Aucun travail pour le jeu.
//!   Sans `McfAmbiancePlugin`, la ressource reste sans effet.

use bevy::prelude::*;
use mcf_ambiance::lueur::{OeilLueur, PointBati, ZonesLueur, zones_depuis_bati};
use mcf_carte::Batiment;
use mcf_geo::{P2, polygone};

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
            ),
        );
    }
}

fn zones_du_monde(mut commandes: Commands, monde: Res<MondeCharge>) {
    let m = &monde.0;
    let zones = zones_depuis_bati(points_lueur(m.batiments().values(), |p| m.hauteur(p)));
    commandes.insert_resource(ZonesLueur { zones });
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

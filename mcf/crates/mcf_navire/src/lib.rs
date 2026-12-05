//! Navires MCF : flottaison sur la houle de [`mcf_meteo`], voiles au vent, gouvernail, sillage.
//!
//! Tout est **natif** : un jeu (piraterie, RP) pose un modèle glTF de navire avec [`NavireAuto`] et un [`Barre`],
//! et obtient un navire qui flotte sur les vraies vagues, gîte, tangue, avance selon son allure au vent réel de la
//! météo, tourne à la barre, gonfle et fait faseyer ses voiles, laisse un sillage. Rien d'autre à écrire.
//!
//! - Physique ([`McfNavirePlugin`], sans rendu, aussi pour le serveur) : [`Navire`], [`Mouvement`], [`Barre`],
//!   [`EtatNavigation`], intégrés en `FixedUpdate` (voir [`physique`]).
//! - Rendu ([`McfNavireRenduPlugin`], feature `rendu`) : construction automatique depuis le modèle
//!   ([`NavireAuto`]), voiles en tissu (déploiement et ferlage animés, creux au vent, faseyement, ondulations :
//!   voir [`toile`]), sillage et écume d'étrave.
//!
//! Repère du navire : celui du modèle, **avant vers +X**, Y en haut, tribord vers +Z.
//!
//! ```no_run
//! use bevy::prelude::*;
//! use mcf_meteo::{McfMeteoPlugin, McfOceanPlugin};
//! use mcf_navire::{Barre, McfNavirePlugin, McfNavireRenduPlugin, NavireAuto};
//!
//! fn main() {
//!     App::new()
//!         .add_plugins((DefaultPlugins, McfMeteoPlugin, McfOceanPlugin, McfNavirePlugin, McfNavireRenduPlugin))
//!         .add_systems(Startup, |mut c: Commands, assets: Res<AssetServer>| {
//!             c.spawn((
//!                 WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset("bateaux/voilier_pirate.glb"))),
//!                 NavireAuto::default(),
//!                 Barre::default(),
//!             ));
//!         })
//!         .run();
//! }
//! ```

pub mod carene;
pub mod chutes;
pub mod eau_pont;
pub mod physique;
pub mod pont;
pub mod voile;

#[cfg(feature = "rendu")]
mod auto;
#[cfg(feature = "rendu")]
pub mod ecoutes;
#[cfg(feature = "rendu")]
pub mod entree;
#[cfg(feature = "rendu")]
pub mod pavillon;
#[cfg(feature = "rendu")]
pub mod rendu;
#[cfg(feature = "rendu")]
pub mod toile;

use bevy::prelude::*;
use mcf_meteo::rivage::{hauteur_eau, params_bord};
use mcf_meteo::{CarteRivage, ChampVent, EtatMeteo, MerDuVent, Ocean, ParametresRivage};

pub use carene::Carene;
pub use physique::{
    Allure, Barre, EtatNavigation, Gouvernail, Mouvement, Navire, ReglagesNavigation, Resistance,
    pas_simulation,
};
pub use voile::{TypeVoile, Voile};

#[cfg(feature = "rendu")]
pub use auto::NavireAuto;
#[cfg(feature = "rendu")]
pub use rendu::McfNavireRenduPlugin;

/// Systèmes de la simulation des navires (`FixedUpdate`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimulationNavires;

/// Physique des navires. Nécessite [`mcf_meteo::McfMeteoPlugin`] (houle et vent).
pub struct McfNavirePlugin;

impl Plugin for McfNavirePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ReglagesNavigation>()
            .register_type::<Mouvement>()
            .register_type::<Barre>()
            .register_type::<EtatNavigation>()
            .add_systems(
                FixedUpdate,
                (simuler, simuler_eau_pont).chain().in_set(SimulationNavires),
            );
    }
}

/// Marge (m) sous laquelle la houle seule dit que la mer est loin d'un point du bord : pas de lecture exacte.
const ECART_SUR_M: f32 = 1.5;

/// Eau embarquée sur le pont (voir [`eau_pont`]) : même mer que la physique.
#[allow(clippy::type_complexity)]
fn simuler_eau_pont(
    temps: Res<Time>,
    reglages: Res<ReglagesNavigation>,
    ocean: Option<Res<Ocean>>,
    meteo: Option<Res<EtatMeteo>>,
    mer: Option<Res<MerDuVent>>,
    rivage: Option<Res<CarteRivage>>,
    parametres_rivage: Option<Res<ParametresRivage>>,
    mut navires: Query<(&mut eau_pont::EauPont, &Transform, Option<&mut Navire>)>,
) {
    let dt = temps.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let bord = match (&meteo, &parametres_rivage) {
        (Some(m), Some(p)) => Some(params_bord(m, p)),
        _ => None,
    };
    let eau = |x: f32, z: f32| match (&ocean, &rivage, &bord) {
        (Some(o), Some(c), Some(b)) => Some(hauteur_eau(o, mer.as_deref(), c, b, x, z)),
        (Some(o), ..) => Some(o.hauteur(x, z)),
        _ => None,
    };
    for (mut e, t, mut navire) in &mut navires {
        let haut = t.rotation.inverse() * Vec3::Y;
        let t = *t;
        let lue = navire.as_ref().and_then(|n| n.eau_lue.clone());
        e.avancer(haut, dt, |x, z, y| {
            let p = t.transform_point(Vec3::new(x, y, z));
            // L'eau que la physique vient de lire sous la coque : aucune lecture de plus, la même eau qui porte le
            // navire.
            if let Some(l) = &lue {
                return l.hauteur(x, z) - p.y;
            }
            // La hauteur exacte de la mer (houle + mer du vent FFT + vagues de bord) coûte ≈ 70 µs : la houle seule
            // (quelques µs) suffit à écarter un pavois que la mer n'approche pas, la FFT n'ajoutant que quelques
            // dizaines de cm.
            match &ocean {
                Some(o) if o.hauteur(p.x, p.z) - p.y < -ECART_SUR_M => o.hauteur(p.x, p.z) - p.y,
                _ => eau(p.x, p.z).map_or(f32::NAN, |h| h - p.y),
            }
        });
        // Le poids de l'eau embarquée pèse sur le navire au pas suivant (si activé, voir `ReglagesNavigation`).
        if let Some(n) = navire.as_mut() {
            if reglages.eau_embarquee_pese {
                n.charges = e.charges();
            } else if !n.charges.is_empty() {
                n.charges.clear();
            }
        }
    }
}

#[allow(clippy::type_complexity)]
fn simuler(
    temps: Res<Time>,
    reglages: Res<ReglagesNavigation>,
    ocean: Option<Res<Ocean>>,
    meteo: Option<Res<EtatMeteo>>,
    champ: Option<Res<ChampVent>>,
    mer: Option<Res<MerDuVent>>,
    rivage: Option<Res<CarteRivage>>,
    parametres_rivage: Option<Res<ParametresRivage>>,
    mut navires: Query<(
        &mut Navire,
        &mut Transform,
        &mut Mouvement,
        &Barre,
        &mut EtatNavigation,
    )>,
) {
    let dt = temps.delta_secs();
    let n = reglages.sous_pas.max(1);
    // Même eau que celle qu'on voit : houle, mer du vent (FFT, réplique CPU) et vagues de bord près des côtes.
    let bord = match (&meteo, &parametres_rivage) {
        (Some(m), Some(p)) => Some(params_bord(m, p)),
        _ => None,
    };
    let eau = |x: f32, z: f32| match (&ocean, &rivage, &bord) {
        (Some(o), Some(c), Some(b)) => hauteur_eau(o, mer.as_deref(), c, b, x, z),
        (Some(o), ..) => o.hauteur(x, z),
        _ => 0.0,
    };
    let vent = |p: Vec3| match (&champ, &meteo) {
        (Some(c), Some(m)) => {
            let v = c.echantillonner(m, p).vitesse;
            Vec3::new(v.x, 0.0, v.z)
        }
        _ => Vec3::ZERO,
    };
    for (mut navire, mut t, mut m, barre, mut etat) in &mut navires {
        // L'eau de l'image précédente (même ocean, temps d'avant) : vitesse verticale de la surface.
        navire.eau_precedente = navire.eau_lue.take().map(|e| (e, dt));
        for _ in 0..n {
            *etat = pas_simulation(
                &mut navire,
                &mut t,
                &mut m,
                barre,
                &eau,
                &vent,
                &reglages,
                dt / n as f32,
            );
        }
    }
}

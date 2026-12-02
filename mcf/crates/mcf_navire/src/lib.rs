//! Navires MCF : flottaison sur la houle de [`mcf_meteo`], voiles au vent, gouvernail, sillage.
//!
//! Tout est **natif** : un jeu (piraterie, RP) pose un modèle glTF de navire avec [`NavireAuto`] et un [`Barre`],
//! et obtient un navire qui flotte sur les vraies vagues, gîte, tangue, avance selon son allure au vent réel de la
//! météo, tourne à la barre, gonfle et fait faseyer ses voiles, laisse un sillage. Rien d'autre à écrire.
//!
//! - Physique ([`McfNavirePlugin`], sans rendu, aussi pour le serveur) : [`Navire`], [`Mouvement`], [`Barre`],
//!   [`EtatNavigation`], intégrés en `FixedUpdate` (voir [`physique`]).
//! - Rendu ([`McfNavireRenduPlugin`], feature `rendu`) : construction automatique depuis le modèle
//!   ([`NavireAuto`]), voiles en tissu (gonflement, faseyement, ondulation), sillage et écume d'étrave.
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
pub mod physique;
pub mod voile;

#[cfg(feature = "rendu")]
mod auto;
#[cfg(feature = "rendu")]
pub mod pavillon;
#[cfg(feature = "rendu")]
pub mod rendu;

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
            .add_systems(FixedUpdate, simuler.in_set(SimulationNavires));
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

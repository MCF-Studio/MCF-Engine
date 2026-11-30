//! Matériau « météo » : le `StandardMaterial` de Bevy, mouillé, avec flaques et neige selon [`SurfacesMeteo`].
//!
//! Utilisation : remplacer `MeshMaterial3d<StandardMaterial>` par `MeshMaterial3d<MateriauMeteo>` sur les
//! surfaces qui doivent réagir à la météo (sol, routes, toits, rochers), avec [`materiau_meteo`]. Les valeurs
//! globales sont recopiées dans chaque matériau seulement quand elles changent de façon visible.
//!
//! Objets (bâtiments, véhicules, décor) : poser [`ObjetMeteo`] sur leur racine suffit. Tous les maillages en
//! dessous, même chargés plus tard (scène glTF), passent au matériau météo avec le givre : rien à faire à la main.

use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::MiseAJourMeteo;
use crate::abris::CarteAbris;
use crate::etat::EtatMeteo;
use crate::surfaces::SurfacesMeteo;

/// `StandardMaterial` + extension météo.
pub type MateriauMeteo = ExtendedMaterial<StandardMaterial, ExtensionMeteo>;

/// Uniformes de l'extension (même ordre que `ExtensionMeteo` dans `materiau_meteo.wesl`).
#[derive(ShaderType, Reflect, Debug, Clone, Copy, PartialEq)]
pub struct UniformesSurface {
    /// Sol mouillé, `[0, 1]`.
    pub mouillage: f32,
    /// Remplissage des flaques, `[0, 1]`.
    pub flaques: f32,
    /// Couverture de neige, `[0, 1]`.
    pub neige: f32,
    /// Intensité de la pluie (ondulations), `[0, 1]`.
    pub pluie: f32,
    /// Porosité du matériau : 0 = métal / verre, 1 = très poreux (terre, béton brut).
    pub porosite: f32,
    /// 0 = jamais de flaques (murs, toits en pente), 1 = sol.
    pub reception_flaques: f32,
    /// Givre sur les objets (arêtes, vitres), `[0, 1]`.
    pub givre: f32,
    /// Le matériau reçoit le givre (objets : bâtiments, véhicules, décor) ; 0 pour le sol et les routes.
    pub reception_givre: f32,
    /// Carte des abris : origine x, origine z, côté d'une case, cases par côté (0 = pas de carte).
    pub abris: Vec4,
}

impl Default for UniformesSurface {
    fn default() -> Self {
        Self {
            mouillage: 0.0,
            flaques: 0.0,
            neige: 0.0,
            pluie: 0.0,
            porosite: 0.5,
            reception_flaques: 1.0,
            givre: 0.0,
            reception_givre: 0.0,
            abris: Vec4::new(0.0, 0.0, 1.0, 0.0),
        }
    }
}

/// Extension météo du `StandardMaterial`.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct ExtensionMeteo {
    /// Uniformes (mis à jour par le plugin).
    #[uniform(100)]
    pub uniformes: UniformesSurface,
    /// Carte des abris (R32Float, lue sans filtrage).
    #[texture(101, filterable = false)]
    pub carte_abris: Handle<Image>,
}

impl MaterialExtension for ExtensionMeteo {
    fn fragment_shader() -> ShaderRef {
        chemin_shader()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        chemin_shader()
    }
}

fn chemin_shader() -> ShaderRef {
    ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("materiau_meteo.wesl")).with_source("embedded"))
}

/// Crée un matériau météo à partir d'un `StandardMaterial`.
/// `porosite` : 0 = métal / verre, 1 = terre. `reception_flaques` : 0 pour les murs et toits en pente, 1 pour le sol.
pub fn materiau_meteo(
    base: StandardMaterial,
    porosite: f32,
    reception_flaques: f32,
    carte: &CarteAbris,
) -> MateriauMeteo {
    MateriauMeteo {
        base,
        extension: ExtensionMeteo {
            uniformes: UniformesSurface {
                porosite: porosite.clamp(0.0, 1.0),
                reception_flaques: reception_flaques.clamp(0.0, 1.0),
                ..default()
            },
            carte_abris: carte.image.clone(),
        },
    }
}

/// Marque un objet (bâtiment, véhicule, décor) : ses maillages et ceux de ses descendants reçoivent la météo
/// (mouillé, neige sur le dessus, givre), sans flaques. Voir [`convertir_objets`].
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct ObjetMeteo;

/// Matériau météo d'un objet, d'après son `StandardMaterial` : porosité devinée (métal, verre / surface lisse,
/// reste), pas de flaques, givre.
pub fn materiau_objet(base: StandardMaterial, carte: Option<&CarteAbris>) -> MateriauMeteo {
    let porosite = if base.metallic > 0.5 {
        0.1
    } else if base.perceptual_roughness < 0.3 {
        0.2
    } else {
        0.6
    };
    MateriauMeteo {
        base,
        extension: ExtensionMeteo {
            uniformes: UniformesSurface {
                porosite,
                reception_flaques: 0.0,
                reception_givre: 1.0,
                ..default()
            },
            carte_abris: carte.map(|c| c.image.clone()).unwrap_or_default(),
        },
    }
}

/// Matériaux d'objets déjà convertis : un `StandardMaterial` partagé (glTF instancié des centaines de fois) ne donne
/// qu'un seul matériau météo.
#[derive(Resource, Default)]
struct ConversionsObjets(std::collections::HashMap<AssetId<StandardMaterial>, Handle<MateriauMeteo>>);

/// Passe au matériau météo chaque maillage nouvellement apparu sous un [`ObjetMeteo`]. Un maillage dont le
/// `StandardMaterial` n'est pas encore chargé est repris aux images suivantes.
#[allow(clippy::too_many_arguments)]
fn convertir_objets(
    mut commandes: Commands,
    ajoutes: Query<Entity, Added<MeshMaterial3d<StandardMaterial>>>,
    materiaux_std: Query<&MeshMaterial3d<StandardMaterial>>,
    parents: Query<&ChildOf>,
    marques: Query<(), With<ObjetMeteo>>,
    standards: Res<Assets<StandardMaterial>>,
    mut meteo: ResMut<Assets<MateriauMeteo>>,
    carte: Option<Res<CarteAbris>>,
    mut conversions: ResMut<ConversionsObjets>,
    mut en_attente: Local<Vec<Entity>>,
) {
    let candidats: Vec<Entity> = en_attente.drain(..).chain(ajoutes.iter()).collect();
    for e in candidats {
        // Déjà converti ou disparu.
        let Ok(m) = materiaux_std.get(e) else {
            continue;
        };
        if !(marques.contains(e) || parents.iter_ancestors(e).any(|a| marques.contains(a))) {
            continue;
        }
        let id = m.0.id();
        let h = match conversions.0.get(&id) {
            Some(h) => h.clone(),
            None => {
                let Some(base) = standards.get(id) else {
                    en_attente.push(e);
                    continue;
                };
                let h = meteo.add(materiau_objet(base.clone(), carte.as_deref()));
                conversions.0.insert(id, h.clone());
                h
            }
        };
        commandes
            .entity(e)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(h));
    }
}

/// Écart en dessous duquel on ne renvoie pas le matériau au GPU (1/256 : invisible à l'œil).
const SEUIL: f32 = 1.0 / 256.0;

/// Recopie les valeurs globales dans les uniformes d'un matériau. Renvoie vrai si quelque chose a changé de façon
/// visible.
pub fn appliquer(u: &mut UniformesSurface, surfaces: &SurfacesMeteo, pluie: f32, abris: Vec4) -> bool {
    let proche = |a: f32, b: f32| (a - b).abs() < SEUIL;
    if proche(u.mouillage, surfaces.mouillage)
        && proche(u.flaques, surfaces.flaques)
        && proche(u.neige, surfaces.neige)
        && proche(u.givre, surfaces.givre)
        && proche(u.pluie, pluie)
        && u.abris == abris
    {
        return false;
    }
    u.mouillage = surfaces.mouillage;
    u.flaques = surfaces.flaques;
    u.neige = surfaces.neige;
    u.givre = surfaces.givre;
    u.pluie = pluie;
    u.abris = abris;
    true
}

/// Plugin du matériau météo. Nécessite [`crate::McfMeteoPlugin`] et [`crate::McfPrecipitationsPlugin`] (carte des
/// abris).
pub struct McfMateriauMeteoPlugin;

impl Plugin for McfMateriauMeteoPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "materiau_meteo.wesl");
        app.add_plugins(MaterialPlugin::<MateriauMeteo>::default())
            .register_type::<ExtensionMeteo>()
            .init_resource::<ConversionsObjets>()
            .add_systems(
                Update,
                (convertir_objets, mettre_a_jour_materiaux).after(MiseAJourMeteo),
            );
    }
}

fn mettre_a_jour_materiaux(
    surfaces: Res<SurfacesMeteo>,
    etat: Res<EtatMeteo>,
    carte: Option<Res<CarteAbris>>,
    mut materiaux: ResMut<Assets<MateriauMeteo>>,
) {
    let abris = carte.as_ref().map_or(Vec4::new(0.0, 0.0, 1.0, 0.0), |c| {
        Vec4::new(
            c.grille.origine.x,
            c.grille.origine.y,
            c.grille.texel,
            c.grille.taille as f32,
        )
    });
    let pluie = etat.pluie();
    // Repère d'abord les matériaux à changer (`iter_mut` les marquerait tous comme modifiés).
    let a_changer: Vec<AssetId<MateriauMeteo>> = materiaux
        .iter()
        .filter(|(_, m)| {
            let mut u = m.extension.uniformes;
            appliquer(&mut u, &surfaces, pluie, abris)
        })
        .map(|(id, _)| id)
        .collect();
    for id in a_changer {
        if let Some(mut m) = materiaux.get_mut(id) {
            appliquer(&mut m.extension.uniformes, &surfaces, pluie, abris);
        }
    }
}

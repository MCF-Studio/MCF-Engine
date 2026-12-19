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
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use crate::MiseAJourMeteo;
use crate::abris::CarteAbris;
use crate::etat::EtatMeteo;
use crate::houle::Ocean;
use crate::ocean::TextureRivage;
use crate::rivage::{CarteRivage, ParametresRivage, hauteur_mouillee, params_bord};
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
    /// Niveau de la mer (m).
    pub niveau_mer: f32,
    /// Hauteur au-dessus de la mer jusqu'où les vagues mouillent le sable (m), voir
    /// [`crate::rivage::hauteur_mouillee`].
    pub hauteur_mouillee: f32,
    /// Givre sur les objets (arêtes, vitres), `[0, 1]`.
    pub givre: f32,
    /// Le matériau reçoit le givre (objets : bâtiments, véhicules, décor) ; 0 pour le sol et les routes.
    pub reception_givre: f32,
    /// 1 si [`ExtensionMeteo::carte_eau`] porte une eau locale (eau embarquée sur un pont), 0 sinon.
    pub eau_locale: f32,
    _r1: f32,
    /// Carte des abris : origine x, origine z, côté d'une case, cases par côté (0 = pas de carte).
    pub abris: Vec4,
    /// Grille du rivage : origine x, origine z, côté (m), 1 si active (0 = pas de sable mouillé par les vagues).
    pub rivage: Vec4,
    /// Carte d'eau locale, lue avec la 2e coordonnée de texture du maillage (`UV_1`, en mètres) : origine u, origine
    /// v, 1 / largeur, 1 / profondeur (m⁻¹).
    pub grille_eau: Vec4,
    /// Neige d'altitude de la carte : altitude de début (m), fondu (m), pente max (tangente), 1 si active. Voir
    /// [`NeigeAltitudeRendu`].
    pub neige_altitude: Vec4,
    /// Vitre de bâtiment allumée la nuit (`mcf_ambiance::fenetres`) : part allumée, jour (en `f32`), luminance, 1 si
    /// le matériau est une vitre. Zéro : pas de vitre (tous les autres matériaux). Jamais touché par [`appliquer`].
    pub vitre: Vec4,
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
            niveau_mer: 0.0,
            hauteur_mouillee: 0.0,
            givre: 0.0,
            reception_givre: 0.0,
            eau_locale: 0.0,
            _r1: 0.0,
            abris: Vec4::new(0.0, 0.0, 1.0, 0.0),
            rivage: Vec4::ZERO,
            grille_eau: Vec4::ZERO,
            neige_altitude: Vec4::ZERO,
            vitre: Vec4::ZERO,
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
    /// Grille du rivage (fond, distance signée, normale), recopiée de l'océan s'il y en a un.
    #[texture(102, filterable = false)]
    pub carte_rivage: Handle<Image>,
    /// Eau locale (eau embarquée sur un pont), filtrée : R = √(h / 0,6 m), G = humidité, B / A = courant
    /// (x, z) en `0,5 + v / 4 m/s`. Voir [`UniformesSurface::grille_eau`].
    #[texture(103)]
    #[sampler(104)]
    pub carte_eau: Handle<Image>,
    /// Peinture du sol du morceau de terrain (revêtements peints, `mcf_carte::peinture`), lue sans filtrage :
    /// R = code de surface / 255, G = couverture. Voir [`UniformesSol::peinture`] ; inactive par défaut.
    #[texture(105, filterable = false)]
    pub carte_peinture: Handle<Image>,
    /// Couleurs des revêtements, une couche par code de surface (couche = code − 1). `None` : tableau de repli (le
    /// `Handle::default()` de Bevy est une image 2D, refusée pour un tableau).
    #[texture(106, dimension = "2d_array")]
    #[sampler(107)]
    pub sol_couleur: Option<Handle<Image>>,
    /// Normales des revêtements (convention OpenGL), mêmes couches.
    #[texture(108, dimension = "2d_array")]
    pub sol_normale: Option<Handle<Image>>,
    /// AO / rugosité / métal des revêtements, mêmes couches.
    #[texture(109, dimension = "2d_array")]
    pub sol_arm: Option<Handle<Image>>,
    /// Placement de la peinture et réglages des couches.
    #[uniform(110)]
    pub sol: UniformesSol,
    /// Dessin vectoriel des routes du morceau ; tampon vide partagé pour les autres objets.
    #[storage(111, read_only)]
    pub routes: Handle<ShaderBuffer>,
    /// Origine XZ, côté d'une cellule et nombre de cellules par côté (0 : désactivé).
    #[uniform(112)]
    pub routes_zone: Vec4,
    /// Portée du dessin routier depuis la caméra 3D (0 : sans limite).
    #[uniform(113)]
    pub distance_routes: f32,
    /// Niveau de la mer, présence de mer, intensité des reflets, autorisation explicite du fond marin.
    /// `w = 1` sur le terrain ; reste à 0 sur les bateaux, bâtiments et autres objets.
    #[uniform(114)]
    pub marin: Vec4,
    /// Sols des biomes du morceau de terrain (onglet Nature de l'éditeur), lue sans filtrage, 4 m par texel :
    /// R = code du sol de biome / 255 (1 à [`SOLS_BIOME`], rang dans [`UniformesSol::sols_biome`]), G = densité du
    /// biome. Voir [`UniformesSol::biomes`] ; inactive par défaut.
    #[texture(115, filterable = false)]
    pub carte_biomes: Handle<Image>,
}

/// Couches des tableaux de textures du sol au plus : revêtements peints, sols des biomes, neige.
pub const COUCHES_SOL: usize = 20;
/// Sols de biome au plus (codes 1 à `SOLS_BIOME` de [`ExtensionMeteo::carte_biomes`]).
pub const SOLS_BIOME: usize = 8;

/// Peinture du sol : placement de [`ExtensionMeteo::carte_peinture`] et réglages des couches (même ordre que
/// `UniformesSol` dans `materiau_meteo.wesl`).
#[derive(ShaderType, Reflect, Debug, Clone, Copy, PartialEq)]
pub struct UniformesSol {
    /// Position (m) x, z du coin du premier texel de la carte de peinture, texels par mètre, 1 si active.
    pub peinture: Vec4,
    /// Par couche : x = 1 / répétition de la texture (m⁻¹), y = porosité (mouillé, voir
    /// [`UniformesSurface::porosite`]), z = relief (mélange par hauteur entre revêtements, 0 à 1), w = 1 pour une texture sans motif (relue
    /// tournée par plaques contre la répétition visible).
    pub couches: [Vec4; COUCHES_SOL],
    /// Placement de [`ExtensionMeteo::carte_biomes`] : coin x, z du premier texel (m), texels par mètre, 1 si active.
    pub biomes: Vec4,
    /// Par code de sol de biome (rang = code − 1) : x = couche A, y = couche B (rangs dans les tableaux), z = part
    /// de la couche B (0 à 1, par plaques de bruit), w = 1 si le code est défini.
    pub sols_biome: [Vec4; SOLS_BIOME],
    /// Neige PBR du terrain : x, y, z = couches de neige (rangs dans les tableaux), w = 1 si les tableaux portent
    /// la neige. Sinon la neige reste l'aplat blanc des objets.
    pub neige: Vec4,
}

impl Default for UniformesSol {
    fn default() -> Self {
        Self {
            peinture: Vec4::ZERO,
            couches: [Vec4::new(0.5, 0.5, 0.0, 0.0); COUCHES_SOL],
            biomes: Vec4::ZERO,
            sols_biome: [Vec4::ZERO; SOLS_BIOME],
            neige: Vec4::ZERO,
        }
    }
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
            carte_rivage: Handle::default(),
            carte_eau: Handle::default(),
            ..default()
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
            // Posée par `mettre_a_jour_materiaux` quand une grille du rivage existe, comme pour `materiau_meteo`.
            carte_rivage: Handle::default(),
            carte_eau: Handle::default(),
            ..default()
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
            .try_remove::<MeshMaterial3d<StandardMaterial>>()
            .try_insert(MeshMaterial3d(h));
    }
}

/// Écart en dessous duquel on ne renvoie pas le matériau au GPU (1/256 : invisible à l'œil).
const SEUIL: f32 = 1.0 / 256.0;

/// Sable mouillé par les vagues de bord : grille du rivage, niveau de la mer et hauteur atteinte par l'eau.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RiveMouillee {
    /// Grille du rivage : `(0, 0, 0, 1 si active)`. L'origine et le côté sont dans la dernière ligne de la texture
    /// du rivage (`ocean::image_rivage`) : la grille suit la caméra, et la recopier dans chaque matériau météo
    /// refaisait la préparation de tous les matériaux à chaque reconstruction (C-2026-12-15-E3).
    pub grille: Vec4,
    /// Niveau de la mer (m).
    pub niveau: f32,
    /// Hauteur au-dessus de la mer jusqu'où le sable est mouillé (m).
    pub hauteur: f32,
}

/// Neige d'altitude de la carte, pour le shader : copie de `NeigeAltitude` (`mcf_vegetation`, champ `neige` de
/// `vegetation.json`), posée par l'hôte (éditeur, jeu) quand la carte change. Absente ou `None` = pas de neige
/// d'altitude. Le shader prend le plus fort de cette neige et de la neige météo.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct NeigeAltitudeRendu(pub Option<ReglageNeigeAltitude>);

/// Réglage de la neige d'altitude (mêmes champs et mêmes bornes que `mcf_vegetation::NeigeAltitude`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReglageNeigeAltitude {
    /// Altitude où la neige commence à paraître (m).
    pub altitude_debut_m: f32,
    /// Largeur du fondu (m) : neige pleine à `altitude_debut_m + fondu_m`.
    pub fondu_m: f32,
    /// Pente au-delà de laquelle la neige ne tient pas (tangente ; 1,0 = 45°).
    pub pente_max: f32,
}

impl NeigeAltitudeRendu {
    /// Valeur de [`UniformesSurface::neige_altitude`]. Une valeur non finie ou hors bornes désactive la neige
    /// (la carte est validée au chargement ; ceci protège le GPU d'une division par zéro).
    pub fn uniforme(&self) -> Vec4 {
        match self.0 {
            Some(r)
                if r.altitude_debut_m.is_finite()
                    && r.fondu_m.is_finite()
                    && r.fondu_m >= 1.0
                    && r.pente_max.is_finite()
                    && r.pente_max >= 0.1 =>
            {
                Vec4::new(r.altitude_debut_m, r.fondu_m, r.pente_max, 1.0)
            }
            _ => Vec4::ZERO,
        }
    }
}

/// Recopie les valeurs globales dans les uniformes d'un matériau. Renvoie vrai si quelque chose a changé de façon
/// visible.
pub fn appliquer(
    u: &mut UniformesSurface,
    surfaces: &SurfacesMeteo,
    pluie: f32,
    abris: Vec4,
    rive: RiveMouillee,
    neige_altitude: Vec4,
) -> bool {
    let proche = |a: f32, b: f32| (a - b).abs() < SEUIL;
    // Hauteurs en mètres : 1 cm près.
    let proche_m = |a: f32, b: f32| (a - b).abs() < 0.01;
    if proche(u.mouillage, surfaces.mouillage)
        && proche(u.flaques, surfaces.flaques)
        && proche(u.neige, surfaces.neige)
        && proche(u.givre, surfaces.givre)
        && proche(u.pluie, pluie)
        && u.abris == abris
        && u.rivage == rive.grille
        && proche_m(u.niveau_mer, rive.niveau)
        && proche_m(u.hauteur_mouillee, rive.hauteur)
        && u.neige_altitude == neige_altitude
    {
        return false;
    }
    u.mouillage = surfaces.mouillage;
    u.flaques = surfaces.flaques;
    u.neige = surfaces.neige;
    u.givre = surfaces.givre;
    u.pluie = pluie;
    u.abris = abris;
    u.rivage = rive.grille;
    u.niveau_mer = rive.niveau;
    u.hauteur_mouillee = rive.hauteur;
    u.neige_altitude = neige_altitude;
    true
}

/// Plugin du matériau météo. Nécessite [`crate::McfMeteoPlugin`] et [`crate::McfPrecipitationsPlugin`] (carte des
/// abris).
pub struct McfMateriauMeteoPlugin;

impl Plugin for McfMateriauMeteoPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "materiau_meteo.wesl");
        bevy::shader::load_shader_library!(app, "routes_peintes.wesl");
        bevy::shader::load_shader_library!(app, "vitres_allumees.wesl");
        app.world_mut()
            .resource_mut::<Assets<ShaderBuffer>>()
            .insert(
                Handle::<ShaderBuffer>::default().id(),
                ShaderBuffer::from(vec![Vec4::ZERO]),
            )
            .expect("identifiant réservé au tampon de routes vide");
        app.add_plugins(MaterialPlugin::<MateriauMeteo>::default())
            .register_type::<ExtensionMeteo>()
            .init_resource::<ConversionsObjets>()
            .add_systems(
                Update,
                (convertir_objets, mettre_a_jour_materiaux).after(MiseAJourMeteo),
            );
    }
}

#[allow(clippy::too_many_arguments)]
fn mettre_a_jour_materiaux(
    surfaces: Res<SurfacesMeteo>,
    etat: Res<EtatMeteo>,
    carte: Option<Res<CarteAbris>>,
    ocean: Option<Res<Ocean>>,
    rivage: Option<Res<CarteRivage>>,
    parametres_rivage: Option<Res<ParametresRivage>>,
    texture_rivage: Option<Res<TextureRivage>>,
    neige_altitude: Option<Res<NeigeAltitudeRendu>>,
    mut materiaux: ResMut<Assets<MateriauMeteo>>,
) {
    let rive = match (&ocean, &rivage, &parametres_rivage) {
        (Some(ocean), Some(rivage), Some(parametres)) => RiveMouillee {
            // Origine et côté : dans la texture du rivage (voir `RiveMouillee::grille`).
            grille: if rivage.grille().is_some() {
                Vec4::W
            } else {
                Vec4::ZERO
            },
            niveau: ocean.niveau,
            hauteur: hauteur_mouillee(&params_bord(&etat, parametres)),
        },
        _ => RiveMouillee::default(),
    };
    let image_rivage = texture_rivage.map(|t| t.0.clone()).unwrap_or_default();
    let abris = carte
        .as_ref()
        .map_or(Vec4::new(0.0, 0.0, 1.0, 0.0), |c| c.grille.uniforme());
    let pluie = etat.pluie();
    let neige = neige_altitude.map_or(Vec4::ZERO, |n| n.uniforme());
    // Repère d'abord les matériaux à changer (`iter_mut` les marquerait tous comme modifiés).
    let a_changer: Vec<AssetId<MateriauMeteo>> = materiaux
        .iter()
        .filter(|(_, m)| {
            let mut u = m.extension.uniformes;
            appliquer(&mut u, &surfaces, pluie, abris, rive, neige)
                || m.extension.carte_rivage != image_rivage
        })
        .map(|(id, _)| id)
        .collect();
    for id in a_changer {
        if let Some(mut m) = materiaux.get_mut(id) {
            appliquer(&mut m.extension.uniformes, &surfaces, pluie, abris, rive, neige);
            m.extension.carte_rivage = image_rivage.clone();
        }
    }
}

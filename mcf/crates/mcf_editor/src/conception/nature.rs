//! Onglet Nature (consigne N1, spec `mcf/docs/vegetation.md` § 11 et 12) : biomes peints au pinceau, densité
//! globale, neige d'altitude, aperçu des vraies plantes.
//!
//! - Palettes : `assets/nature/biomes.json`, lues une fois (`mcf_carte::io::lire_palettes` : taille bornée, clés en
//!   double refusées, bornes vérifiées). Un fichier refusé n'empêche pas d'ouvrir la carte : l'onglet le dit.
//! - Pinceau : `outils::souris` note le coup (`Edition::coup_nature`, il garde ses règles de clic) ; ce module
//!   l'applique à la carte (`Carte::peindre_nature`). Un geste = une étape d'historique (fermée au relâchement).
//! - Aperçu : les plantes des biomes peints autour du point visé par la caméra 3D, bornées en nombre
//!   ([`MAX_APERCU`]) et en distance ([`RAYON_APERCU_M`]). Ce n'est pas le rendu du jeu : il est retiré quand le
//!   rendu V4 (streaming `mcf_monde::flux`) est branché. Pas de second système de chunks : une liste d'entités.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::{camera::visibility::RenderLayers, prelude::*, world_serialization::WorldInstanceReady};
use bevy_egui::egui;
use mcf_carte::relief::Relief;
use mcf_vegetation::{
    Biome, Cellule, Generateur, IdInstance, NeigeAltitude, Obstacles, Polygone, Terrain, Troncon,
    VegetationCarte,
};

use super::{
    COUCHE_3D, Edition, Outil, Projet,
    bibliotheque::{self, Catalogue as Bibliotheque},
    calques::{Calque, Categorie},
    camera::Orbite,
    decor::Modeles,
};
use crate::theme;

/// Rayon de l'aperçu autour du point visé par la caméra 3D (m).
pub const RAYON_APERCU_M: f32 = 160.0;
/// Plantes de l'aperçu au plus (les strates hautes d'abord : arbres, puis sous-bois, puis herbe).
pub const MAX_APERCU: usize = 4_000;
/// Pendant un geste, l'aperçu est refait au plus une fois par cet intervalle (s).
const PAUSE_GESTE_S: f32 = 0.25;
/// Rayon du pinceau (m), bornes de `CoucheDensite::peindre`.
pub const RAYON_MIN_M: f64 = 2.0;
/// Rayon maximal du pinceau (m).
pub const RAYON_MAX_M: f64 = 300.0;

pub struct NaturePlugin;

impl Plugin for NaturePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PalettesNature::charger())
            .init_resource::<Apercu>()
            .add_systems(
                Update,
                (appliquer_coup, apercu)
                    .chain()
                    .after(super::outils::SystemesOutils)
                    .in_set(crate::moteur::CARTE),
            );
    }
}

/// Palettes de biomes livrées avec l'éditeur, dans l'ordre du fichier (rang = `Outil::PeindreNature`).
#[derive(Resource, Default)]
pub struct PalettesNature {
    /// Biomes `(identifiant, palette)`.
    pub biomes: Vec<(String, Biome)>,
    /// Erreur de lecture (fichier absent ou refusé).
    pub erreur: Option<String>,
}

impl PalettesNature {
    fn charger() -> Self {
        let chemin = bibliotheque::racine_assets().join("nature").join("biomes.json");
        match mcf_carte::io::lire_palettes(&chemin) {
            Ok(p) => Self {
                biomes: p.biomes.into_iter().collect(),
                erreur: None,
            },
            Err(e) => {
                warn!("palettes de biomes refusées : {e}");
                Self {
                    biomes: Vec::new(),
                    erreur: Some(e),
                }
            }
        }
    }
}

/// Plantes de l'aperçu : (biome, strate, instance) → entité.
#[derive(Resource, Default)]
struct Apercu {
    plantes: HashMap<(String, usize, IdInstance), Entity>,
}

/// Racine d'une plante de l'aperçu.
#[derive(Component)]
struct PlanteApercu;

/// Applique le coup de pinceau noté par `outils::souris`.
fn appliquer_coup(
    temps: Res<Time>,
    palettes: Res<PalettesNature>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
) {
    let Some(p) = edition.coup_nature.take() else {
        return;
    };
    let Outil::PeindreNature(choix) = edition.outil else {
        return;
    };
    let biome = match choix {
        Some(i) => match palettes.biomes.get(usize::from(i)) {
            Some((id, b)) => Some((id.as_str(), b)),
            None => return,
        },
        None => None,
    };
    let dt = f64::from(temps.delta_secs()).min(0.05);
    let force = (edition.nature_debit * 8.0 * dt).clamp(0.01, 1.0);
    let rayon = edition.nature_rayon.clamp(RAYON_MIN_M, RAYON_MAX_M);
    if let Err(e) = projet.carte.peindre_nature(biome, p, rayon, force) {
        projet.echec(e);
    }
}

/// Terrain final de la carte vu par le générateur (interpolation bilinéaire déterministe du relief).
struct TerrainCarte<'a>(&'a Relief);

impl Terrain for TerrainCarte<'_> {
    fn altitude(&self, x: f32, z: f32) -> f32 {
        self.0.hauteur([f64::from(x), f64::from(z)]) as f32
    }

    fn pente(&self, x: f32, z: f32) -> f32 {
        let n = self.0.normale([f64::from(x), f64::from(z)]);
        let ny = n[1].abs().max(1e-3);
        ((1.0 - ny * ny).max(0.0).sqrt() / ny) as f32
    }
}

/// Obstacles de l'aperçu : routes (emprise de leurs bandes) et empreintes des bâtiments. Un obstacle refusé (trop
/// grand, hors bornes) est ignoré : l'aperçu n'est pas la donnée du jeu.
fn obstacles(projet: &mut Projet) -> Obstacles {
    let mer = projet.carte.manifeste.niveau_eau_m.map_or(-1.0e4, |m| m as f32);
    let mut o = Obstacles::new(mer);
    let derive = projet.carte.derive();
    for t in derive.geo.troncons.values() {
        let Some(&debut) = t.axe_rogne.first() else {
            continue;
        };
        let demi = t
            .bandes
            .iter()
            .flat_map(|b| b.gauche.first().into_iter().chain(b.droite.first()))
            .map(|q| mcf_geo::distance(*q, debut))
            .fold(0.0_f64, f64::max) as f32;
        for s in t.axe_rogne.windows(2) {
            let _ = o.ajouter_route(Troncon {
                a: [s[0][0] as f32, s[0][1] as f32],
                b: [s[1][0] as f32, s[1][1] as f32],
                demi_largeur_m: demi.min(100.0),
            });
        }
    }
    for b in projet.carte.batiments.values() {
        let points = b.empreinte.iter().map(|q| [q[0] as f32, q[1] as f32]).collect();
        if let Ok(p) = Polygone::nouveau(points) {
            let _ = o.ajouter_batiment(p);
        }
    }
    o
}

/// Une plante retenue pour l'aperçu.
struct Retenue {
    cle: (String, usize, IdInstance),
    modele: String,
    transform: Transform,
    /// Rang de la strate dans le biome (0 = arbres en tête), puis distance au centre : ordre de la borne.
    tri: (usize, u32),
}

/// Plantes des biomes peints autour de `centre`, triées (strate, distance), bornées à [`MAX_APERCU`].
fn plantes_autour(
    v: &VegetationCarte,
    obstacles: &Obstacles,
    relief: &Relief,
    centre: Vec2,
) -> (Vec<Retenue>, usize) {
    let terrain = TerrainCarte(relief);
    let mut retenues = Vec::new();
    let a = Cellule::du_point_m(centre.x - RAYON_APERCU_M, centre.y - RAYON_APERCU_M);
    let b = Cellule::du_point_m(centre.x + RAYON_APERCU_M, centre.y + RAYON_APERCU_M);
    for s in v.strates() {
        let Some(biome) = v.biomes.get(s.biome) else {
            continue;
        };
        let Some(strate) = biome.biome.strates.get(s.rang_strate) else {
            continue;
        };
        let Ok(g) = Generateur::peint(
            s.id_zone,
            s.graine,
            v.densite_globale,
            s.densite,
            &s.prereglage,
            obstacles,
            &terrain,
        ) else {
            continue;
        };
        let g = g.avec_neige(s.neige);
        for x in a.x..=b.x {
            for z in a.z..=b.z {
                let c = Cellule { x, z };
                if !s.densite.touche(c) {
                    continue;
                }
                for i in g.generer_cellule(c).0 {
                    let Some(plante) = strate.plantes.get(i.catalogue as usize) else {
                        continue;
                    };
                    let [px, py, pz] = i.position_m();
                    let d = Vec2::new(px, pz).distance(centre);
                    if d > RAYON_APERCU_M.min(plante.distance_m) {
                        continue;
                    }
                    let tour = std::f32::consts::TAU / 65_536.0;
                    let lacet = Quat::from_rotation_y(i.rotation_rad());
                    let direction = f32::from(i.inclinaison_direction) * tour;
                    let (sin, cos) = bevy::math::ops::sin_cos(direction);
                    let axe = Vec3::new(cos, 0.0, sin);
                    let penche = Quat::from_axis_angle(axe, f32::from(i.inclinaison_mrad) / 1000.0);
                    retenues.push(Retenue {
                        cle: (s.biome.to_owned(), s.rang_strate, i.id),
                        modele: plante.modele.clone(),
                        transform: Transform::from_xyz(px, py, pz)
                            .with_rotation(penche * lacet)
                            .with_scale(Vec3::splat(plante.echelle_base() * i.echelle())),
                        tri: (s.rang_strate, d as u32),
                    });
                }
            }
        }
    }
    let trouvees = retenues.len();
    retenues.sort_by_key(|r| r.tri);
    retenues.truncate(MAX_APERCU);
    (retenues, trouvees)
}

/// Garde l'aperçu en accord avec la carte, autour du point visé par la caméra 3D. Ne travaille que si la végétation,
/// le terrain ou la case visée ont changé ; pendant un geste, au plus toutes les [`PAUSE_GESTE_S`].
#[allow(clippy::too_many_arguments)]
fn apercu(
    mut commands: Commands,
    assets: Res<AssetServer>,
    biblio: Res<Bibliotheque>,
    orbite: Res<Orbite>,
    temps: Res<Time>,
    boutons: Res<ButtonInput<MouseButton>>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
    mut modeles: ResMut<Modeles>,
    mut etat: ResMut<Apercu>,
    mut transforms: Query<&mut Transform, With<PlanteApercu>>,
    mut vu: Local<Option<(u64, u64, (i32, i32))>>,
    mut dernier: Local<f32>,
) {
    let case = (
        (orbite.cible.x / 32.0).floor() as i32,
        (orbite.cible.z / 32.0).floor() as i32,
    );
    let r = projet.carte.revisions;
    let cle = (
        r.vegetation,
        r.relief.wrapping_add(r.reseau).wrapping_add(r.batiments),
        case,
    );
    if *vu == Some(cle) {
        return;
    }
    let maintenant = temps.elapsed_secs();
    if boutons.pressed(MouseButton::Left) && maintenant - *dernier < PAUSE_GESTE_S {
        return;
    }
    *vu = Some(cle);
    *dernier = maintenant;
    let debut = std::time::Instant::now();
    let (retenues, trouvees) = if projet.carte.vegetation.biomes.is_empty() {
        (Vec::new(), 0)
    } else {
        let obstacles = obstacles(&mut projet);
        let relief = projet.carte.derive().terrain.clone();
        plantes_autour(
            &projet.carte.vegetation,
            &obstacles,
            &relief,
            Vec2::new(orbite.cible.x, orbite.cible.z),
        )
    };
    let mut gardees = HashSet::new();
    let mut manquants = BTreeMap::new();
    let mut sans_modele = 0;
    for r in retenues {
        let Some(chemin) = modeles.chemin(&biblio, &r.modele) else {
            sans_modele += 1;
            manquants
                .entry(r.modele)
                .or_insert_with_key(|id| Modeles::attendu(&biblio, id));
            continue;
        };
        gardees.insert(r.cle.clone());
        if let Some(e) = etat.plantes.get(&r.cle) {
            if let Ok(mut t) = transforms.get_mut(*e) {
                *t = r.transform;
            }
            continue;
        }
        let scene = assets.load(GltfAssetLabel::Scene(0).from_asset(chemin));
        let e = commands
            .spawn((
                PlanteApercu,
                WorldAssetRoot(scene),
                mcf_meteo::ObjetMeteo,
                r.transform,
                RenderLayers::layer(COUCHE_3D),
                Calque::new(Categorie::Decor, COUCHE_3D),
            ))
            .observe(super::decor::preparer)
            .observe(preparer_feuillage)
            .id();
        etat.plantes.insert(r.cle, e);
    }
    etat.plantes.retain(|k, e| {
        let garder = gardees.contains(k);
        if !garder {
            commands.entity(*e).despawn();
        }
        garder
    });
    edition.nature_apercu = etat.plantes.len();
    let manquants: Vec<(String, String)> = manquants.into_iter().collect();
    if !manquants.is_empty() && manquants != edition.nature_manquants {
        warn!("aperçu nature : {sans_modele} plantes sans modèle ; modèles manquants : {manquants:?}");
    }
    edition.nature_manquants = manquants;
    edition.nature_sans_modele = sans_modele;
    let ms = debut.elapsed().as_secs_f32() * 1000.0;
    if ms > 50.0 {
        debug!(
            "aperçu nature : {} plantes ({trouvees} trouvées) en {ms:.0} ms",
            edition.nature_apercu
        );
    }
}

/// Part de la lumière diffuse qui traverse une feuille (`StandardMaterial::diffuse_transmission`). Une carte de
/// feuillage vue par en dessous (face arrière) reçoit sinon seulement la lumière ambiante : couronne presque noire
/// (mesure N1 : feuillage ≈ 3 fois moins éclairé que le sol, albédo compris). 0,4 : la face au soleil reste la plus
/// claire (au-delà de 0,5, c'est l'inverse, voir la doc de Bevy).
const TRANSMISSION_FEUILLAGE: f32 = 0.4;

/// Réglage d'essai du feuillage (consigne N2, à retirer après le choix) : `MCF_ESSAI_FEUILLAGE` =
/// `<transmission>` ou `<transmission>,sans_ombre` (les feuilles ne reçoivent plus d'ombre portée). Lu une fois.
fn reglage_feuillage() -> (f32, bool) {
    static REGLAGE: std::sync::OnceLock<(f32, bool)> = std::sync::OnceLock::new();
    *REGLAGE.get_or_init(|| {
        let Ok(v) = std::env::var("MCF_ESSAI_FEUILLAGE") else {
            return (TRANSMISSION_FEUILLAGE, false);
        };
        let mut parties = v.split(',');
        let t = parties
            .next()
            .and_then(|t| t.trim().parse::<f32>().ok())
            .filter(|t| t.is_finite())
            .map_or(TRANSMISSION_FEUILLAGE, |t| t.clamp(0.0, 1.0));
        let sans_ombre = parties.any(|p| p.trim() == "sans_ombre");
        info!("essai feuillage : transmission {t}, sans ombre reçue : {sans_ombre}");
        (t, sans_ombre)
    })
}

/// Feuillage : un matériau à découpe alpha et double face (cartes de feuilles, brins d'herbe) laisse passer une part
/// de la lumière. Le matériau d'un glTF est partagé par toutes ses instances : il n'est modifié qu'une fois. Les deux
/// matériaux sont traités : le `StandardMaterial` (pas encore converti) et le matériau météo (déjà converti par
/// `mcf_meteo`, qui copie le `StandardMaterial` à la conversion).
fn preparer_feuillage(
    pret: On<WorldInstanceReady>,
    mut commands: Commands,
    enfants: Query<&Children>,
    standards: Query<&MeshMaterial3d<StandardMaterial>>,
    meteos: Query<&MeshMaterial3d<mcf_meteo::MateriauMeteo>>,
    mut mats_std: ResMut<Assets<StandardMaterial>>,
    mut mats_meteo: ResMut<Assets<mcf_meteo::MateriauMeteo>>,
) {
    let (transmission, sans_ombre) = reglage_feuillage();
    for e in enfants.iter_descendants(pret.event_target()) {
        let mut feuillage = false;
        if let Ok(m) = standards.get(e)
            && let Some(base) = mats_std.get(&m.0)
            && est_feuillage(base)
        {
            feuillage = true;
            if base.diffuse_transmission != transmission
                && let Some(mut base) = mats_std.get_mut(&m.0)
            {
                base.diffuse_transmission = transmission;
            }
        }
        if let Ok(m) = meteos.get(e)
            && let Some(mat) = mats_meteo.get(&m.0)
            && est_feuillage(&mat.base)
        {
            feuillage = true;
            if mat.base.diffuse_transmission != transmission
                && let Some(mut mat) = mats_meteo.get_mut(&m.0)
            {
                mat.base.diffuse_transmission = transmission;
            }
        }
        if feuillage && sans_ombre {
            commands.entity(e).insert(bevy::light::NotShadowReceiver);
        }
    }
}

/// Carte de feuillage : découpe alpha et double face.
fn est_feuillage(m: &StandardMaterial) -> bool {
    matches!(m.alpha_mode, AlphaMode::Mask(_)) && m.double_sided
}

/// Densité estimée de toute la carte : somme, par strate, de la densité × surface peinte × densité globale (une
/// borne haute : l'espacement, les routes et la neige en retirent).
fn instances_estimees(v: &VegetationCarte) -> f64 {
    v.biomes
        .values()
        .map(|b| {
            let ha = f64::from(b.densite.surface_ha());
            b.biome
                .strates
                .iter()
                .map(|s| f64::from(s.densite_ha) * ha)
                .sum::<f64>()
        })
        .sum::<f64>()
        * f64::from(v.densite_globale)
}

/// Remplace la végétation (une étape d'historique), message à l'appui.
fn remplacer(projet: &mut Projet, v: VegetationCarte, message: &str) {
    let r = projet.carte.remplacer_vegetation(v);
    projet.resultat(r, |_| message.to_owned());
}

/// Panneau de l'étape Nature.
pub(super) fn panneau(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    edition: &mut Edition,
    palettes: &PalettesNature,
) {
    if let Some(e) = &palettes.erreur {
        ui.colored_label(
            theme::couleur::ERREUR,
            format!("Palettes de biomes refusées : {e}"),
        );
        return;
    }
    let choix = match edition.outil {
        Outil::PeindreNature(c) => Some(c),
        _ => None,
    };
    theme::titre_section(
        ui,
        "Biome",
        Some(
            "Choisir un biome, puis peindre sur le terrain (clic maintenu). Peindre après les routes et le bâti.",
        ),
    );
    ui.spacing_mut().item_spacing.y = 2.0;
    for (i, (id, b)) in palettes.biomes.iter().enumerate() {
        let i = u16::try_from(i).unwrap_or(u16::MAX);
        let peint = projet.carte.vegetation.biomes.get(id);
        let libelle = match peint {
            Some(p) => format!("{} — {:.1} ha", b.nom, p.densite.surface_ha()),
            None => b.nom.clone(),
        };
        let couleur = couleur_biome(id);
        if theme::choix_pastille(ui, couleur, &libelle, choix == Some(Some(i))).clicked() {
            edition.outil = Outil::PeindreNature(Some(i));
        }
    }
    if theme::choix_pastille(
        ui,
        theme::couleur::CHAMP,
        "Gomme (tous les biomes)",
        choix == Some(None),
    )
    .clicked()
    {
        edition.outil = Outil::PeindreNature(None);
    }
    ui.spacing_mut().item_spacing.y = 6.0;

    theme::titre_section(ui, "Pinceau", None);
    theme::curseur(
        ui,
        "Rayon",
        &mut edition.nature_rayon,
        RAYON_MIN_M..=RAYON_MAX_M,
        "m",
        true,
    );
    theme::curseur(ui, "Débit", &mut edition.nature_debit, 0.05..=1.0, "", false);

    theme::titre_section(
        ui,
        "Densité globale",
        Some("Éclaircit tous les biomes peints après l'espacement (1 = densité de la palette)."),
    );
    let actuelle = projet.carte.vegetation.densite_globale;
    if let Some(d) = curseur_valide(ui, "Densité", actuelle, 0.0..=1.0, "") {
        let mut v = projet.carte.vegetation.clone();
        v.densite_globale = d;
        remplacer(projet, v, &format!("Densité globale : {:.0} %.", d * 100.0));
    }
    let estimees = instances_estimees(&projet.carte.vegetation);
    ui.label(
        egui::RichText::new(format!(
            "≈ {} plantes au plus sur la carte · aperçu : {} plantes",
            grouper(estimees.round() as u64),
            grouper(edition.nature_apercu as u64),
        ))
        .small()
        .color(theme::couleur::TEXTE_DOUX),
    );
    modeles_manquants(ui, edition);

    theme::titre_section(
        ui,
        "Neige d'altitude",
        Some(
            "Le sol blanchit au-dessus de l'altitude de début ; les biomes de plaine s'arrêtent sous la neige.",
        ),
    );
    let neige = projet.carte.vegetation.neige;
    let mut active = neige.is_some();
    if ui.checkbox(&mut active, "Neige sur les sommets").changed() {
        let mut v = projet.carte.vegetation.clone();
        v.neige = active.then(NeigeAltitude::default);
        remplacer(
            projet,
            v,
            if active {
                "Neige d'altitude activée."
            } else {
                "Neige d'altitude retirée."
            },
        );
    }
    if let Some(n) = neige {
        let mut nouvelle = n;
        let mut change = false;
        if let Some(a) = curseur_valide(ui, "Début", n.altitude_debut_m, -1_000.0..=10_000.0, "m") {
            nouvelle.altitude_debut_m = a;
            change = true;
        }
        if let Some(f) = curseur_valide(ui, "Fondu", n.fondu_m, 1.0..=2_000.0, "m") {
            nouvelle.fondu_m = f;
            change = true;
        }
        if let Some(p) = curseur_valide(ui, "Pente maximale", n.pente_max, 0.1..=10.0, "") {
            nouvelle.pente_max = p;
            change = true;
        }
        if change {
            let mut v = projet.carte.vegetation.clone();
            v.neige = Some(nouvelle);
            remplacer(projet, v, "Neige d'altitude réglée.");
        }
    }
}

/// Modèles manquants de l'aperçu (nom + chemin attendu) : un aperçu vide ou incomplet n'est jamais silencieux.
fn modeles_manquants(ui: &mut egui::Ui, edition: &Edition) {
    /// Modèles listés au plus ; le reste est compté.
    const LISTES: usize = 8;
    if edition.nature_manquants.is_empty() {
        return;
    }
    ui.colored_label(
        theme::couleur::ERREUR,
        format!(
            "{} plantes de l'aperçu sans modèle : {} modèle(s) manquant(s).",
            grouper(edition.nature_sans_modele as u64),
            edition.nature_manquants.len(),
        ),
    );
    for (id, attendu) in edition.nature_manquants.iter().take(LISTES) {
        ui.label(
            egui::RichText::new(format!("• {id} — {attendu}"))
                .small()
                .color(theme::couleur::ERREUR),
        );
    }
    let reste = edition.nature_manquants.len().saturating_sub(LISTES);
    if reste > 0 {
        ui.label(
            egui::RichText::new(format!("… et {reste} autre(s) (journal de l'éditeur)."))
                .small()
                .color(theme::couleur::TEXTE_DOUX),
        );
    }
}

/// Curseur qui renvoie la valeur seulement à la fin du réglage (relâchement, ou saisie au clavier) : une étape
/// d'historique par réglage, pas une par image.
fn curseur_valide(
    ui: &mut egui::Ui,
    libelle: &str,
    actuelle: f32,
    plage: std::ops::RangeInclusive<f32>,
    unite: &str,
) -> Option<f32> {
    let id = ui.id().with(("nature", libelle));
    let mut v = ui.data(|m| m.get_temp::<f32>(id)).unwrap_or(actuelle);
    let r = theme::curseur(ui, libelle, &mut v, plage, unite, false);
    if r.dragged() {
        ui.data_mut(|m| m.insert_temp(id, v));
        return None;
    }
    ui.data_mut(|m| m.remove::<f32>(id));
    (v.is_finite() && v != actuelle && (r.drag_stopped() || r.changed())).then_some(v)
}

/// Couleur stable d'un biome (pastille, cercle du pinceau).
pub(super) fn couleur_biome(id: &str) -> egui::Color32 {
    match id {
        "campagne" => egui::Color32::from_rgb(70, 130, 60),
        "prairie" => egui::Color32::from_rgb(150, 190, 80),
        "bord_de_route" => egui::Color32::from_rgb(170, 160, 90),
        "desert" => egui::Color32::from_rgb(215, 180, 110),
        "montagne" => egui::Color32::from_rgb(120, 140, 150),
        _ => {
            let h = id
                .bytes()
                .fold(7u32, |h, o| h.wrapping_mul(31).wrapping_add(u32::from(o)));
            egui::Color32::from_rgb(
                60 + (h % 150) as u8,
                90 + (h / 150 % 120) as u8,
                60 + (h / 18_000 % 100) as u8,
            )
        }
    }
}

/// 12 345 678 → « 12 345 678 ».
fn grouper(n: u64) -> String {
    let s = n.to_string();
    let mut r = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            r.push('\u{202f}');
        }
        r.push(c);
    }
    r
}

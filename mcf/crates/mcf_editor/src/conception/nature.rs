//! Onglet Nature (consigne N1, spec `mcf/docs/vegetation.md` § 11 et 12) : biomes peints au pinceau, densité
//! globale, neige d'altitude. Les plantes sont affichées par le streaming de [`super::nature_flux`] (N3-2).
//!
//! - Palettes : `assets/nature/biomes.json`, lues une fois (`mcf_carte::io::lire_palettes` : taille bornée, clés en
//!   double refusées, bornes vérifiées). Un fichier refusé n'empêche pas d'ouvrir la carte : l'onglet le dit.
//! - Pinceau : `outils::souris` note le coup (`Edition::coup_nature`, il garde ses règles de clic) ; ce module
//!   l'applique à la carte (`Carte::peindre_nature`). Un geste = une étape d'historique (fermée au relâchement).
//! - Feuillage des plantes (matériau à découpe alpha et double face) : transmission diffuse
//!   ([`TRANSMISSION_FEUILLAGE`]).

use bevy::{prelude::*, world_serialization::WorldInstanceReady};
use bevy_egui::egui;
use mcf_carte::relief::Relief;
use mcf_vegetation::{Biome, NeigeAltitude, Obstacles, Polygone, Terrain, Troncon, VegetationCarte};

use super::{Edition, Outil, Projet, bibliotheque, nature_flux::NatureFlux, nature_flux::PlanteNature};
use crate::theme;

/// Rayon du pinceau (m), bornes de `CoucheDensite::peindre`.
pub const RAYON_MIN_M: f64 = 2.0;
/// Rayon maximal du pinceau (m).
pub const RAYON_MAX_M: f64 = 300.0;

pub struct NaturePlugin;

impl Plugin for NaturePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PalettesNature::charger())
            .add_observer(preparer_feuillage)
            .add_systems(
                Update,
                appliquer_coup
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

/// Applique le coup de pinceau noté par `outils::souris`, et le note pour le streaming (chunks à refaire).
pub(super) fn appliquer_coup(
    temps: Res<Time>,
    palettes: Res<PalettesNature>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
    mut flux: ResMut<NatureFlux>,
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
    match projet.carte.peindre_nature(biome, p, rayon, force) {
        Ok(_) => flux.coups.push((p, rayon)),
        Err(e) => projet.echec(e),
    }
}

/// Terrain final de la carte vu par le générateur (interpolation bilinéaire déterministe du relief).
pub(super) struct TerrainCarte<'a>(pub(super) &'a Relief);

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

/// Obstacles des plantes de l'éditeur : routes (emprise de leurs bandes) et empreintes des bâtiments. Un obstacle
/// refusé (trop grand, hors bornes) est ignoré : l'éditeur n'est pas la donnée du jeu.
pub(super) fn obstacles(projet: &mut Projet) -> Obstacles {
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

/// Part de la lumière diffuse qui traverse une feuille (`StandardMaterial::diffuse_transmission`). Une carte de
/// feuillage vue par en dessous (face arrière) reçoit sinon seulement la lumière ambiante : couronne presque noire
/// (mesure N1 : feuillage ≈ 3 fois moins éclairé que le sol, albédo compris). 0,4 : la face au soleil reste la plus
/// claire (au-delà de 0,5, c'est l'inverse, voir la doc de Bevy). Essai N2 du 15/12 (chêne de près, même vue) :
/// couronne RVB moyenne 30 / 37 / 13 à 0,4 ; 27 / 33 / 12 à 0,6 ; 28 / 35 / 14 à 0,4 sans ombre reçue → 0,4 avec ombres.
const TRANSMISSION_FEUILLAGE: f32 = 0.4;

/// Feuillage : un matériau à découpe alpha et double face (cartes de feuilles, brins d'herbe) laisse passer une part
/// de la lumière. Le matériau d'un glTF est partagé par toutes ses instances : il n'est modifié qu'une fois. Les deux
/// matériaux sont traités : le `StandardMaterial` (pas encore converti) et le matériau météo (déjà converti par
/// `mcf_meteo`, qui copie le `StandardMaterial` à la conversion). Observateur global : seules les scènes des plantes
/// ([`PlanteNature`]) sont traitées.
fn preparer_feuillage(
    pret: On<WorldInstanceReady>,
    plantes: Query<(), With<PlanteNature>>,
    enfants: Query<&Children>,
    standards: Query<&MeshMaterial3d<StandardMaterial>>,
    meteos: Query<&MeshMaterial3d<mcf_meteo::MateriauMeteo>>,
    mut mats_std: ResMut<Assets<StandardMaterial>>,
    mut mats_meteo: ResMut<Assets<mcf_meteo::MateriauMeteo>>,
) {
    if !plantes.contains(pret.event_target()) {
        return;
    }
    for e in enfants.iter_descendants(pret.event_target()) {
        if let Ok(m) = standards.get(e)
            && let Some(base) = mats_std.get(&m.0)
            && est_feuillage(base)
            && base.diffuse_transmission != TRANSMISSION_FEUILLAGE
            && let Some(mut base) = mats_std.get_mut(&m.0)
        {
            base.diffuse_transmission = TRANSMISSION_FEUILLAGE;
        }
        if let Ok(m) = meteos.get(e)
            && let Some(mat) = mats_meteo.get(&m.0)
            && est_feuillage(&mat.base)
            && mat.base.diffuse_transmission != TRANSMISSION_FEUILLAGE
            && let Some(mut mat) = mats_meteo.get_mut(&m.0)
        {
            mat.base.diffuse_transmission = TRANSMISSION_FEUILLAGE;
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
            "≈ {} plantes au plus sur la carte · affichées : {} plantes",
            grouper(estimees.round() as u64),
            grouper(edition.nature_apercu as u64),
        ))
        .small()
        .color(theme::couleur::TEXTE_DOUX),
    );
    let b = &edition.nature_flux;
    let [arbres, buissons, herbe] = b.couches;
    ui.label(
        egui::RichText::new(format!(
            "arbres {} ({} chunks) · buissons {} ({}) · herbe {} ({}) · en attente {} chunks",
            grouper(arbres.instances as u64),
            arbres.chunks,
            grouper(buissons.instances as u64),
            buissons.chunks,
            grouper(herbe.instances as u64),
            herbe.chunks,
            b.couches.iter().map(|c| c.file).sum::<usize>() + b.taches + b.prets,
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

/// Modèles manquants des plantes affichées (nom + chemin attendu) : une forêt vide n'est jamais silencieuse.
fn modeles_manquants(ui: &mut egui::Ui, edition: &Edition) {
    /// Modèles listés au plus ; le reste est compté.
    const LISTES: usize = 8;
    if edition.nature_manquants.is_empty() {
        return;
    }
    ui.colored_label(
        theme::couleur::ERREUR,
        format!(
            "{} plantes affichées sans modèle : {} modèle(s) manquant(s).",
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

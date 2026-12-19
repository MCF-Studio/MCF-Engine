//! Onglet Nature (consigne N1, spec `mcf/docs/vegetation.md` § 11 et 12) : biomes peints au pinceau, densité
//! globale, neige d'altitude. Les plantes sont affichées par le streaming de `mcf_monde::rendu::nature`, branché par
//! [`super::nature_flux`] (N5).
//!
//! - Palettes : `assets/nature/biomes.json`, lues une fois (`mcf_carte::io::lire_palettes` : taille bornée, clés en
//!   double refusées, bornes vérifiées). Un fichier refusé n'empêche pas d'ouvrir la carte : l'onglet le dit.
//! - Pinceau : `outils::souris` note le coup (`Edition::coup_nature`, il garde ses règles de clic) ; ce module
//!   l'applique à la carte (`Carte::peindre_nature`). Un geste = une étape d'historique (fermée au relâchement).
//! - Feuillage des plantes (matériau à découpe alpha et double face) : transmission diffuse
//!   (`mcf_monde::rendu::nature::TRANSMISSION_FEUILLAGE`), posée à l'aplatissement des modèles.

use bevy::prelude::*;
use bevy_egui::egui;
use mcf_vegetation::{Biome, NeigeAltitude, VegetationCarte};

use super::{Edition, Outil, Projet, bibliotheque, nature_flux::CoupsNature};
use crate::theme;

/// Rayon du pinceau (m), bornes de `CoucheDensite::peindre`.
pub const RAYON_MIN_M: f64 = 2.0;
/// Rayon maximal du pinceau (m).
pub const RAYON_MAX_M: f64 = 300.0;

pub struct NaturePlugin;

impl Plugin for NaturePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PalettesNature::charger()).add_systems(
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

/// Portée réelle de la gomme de rayon `rayon` (m) : elle change la densité jusqu'à `rayon` +
/// [`mcf_vegetation::densite::MARGE_GOMME_M`] (`CoucheDensite::peindre`). Sert au coup et au cercle du curseur.
pub(super) fn portee_gomme(rayon: f64) -> f64 {
    rayon + f64::from(mcf_vegetation::densite::MARGE_GOMME_M)
}

/// Applique le coup de pinceau noté par `outils::souris`, et le note pour le streaming (chunks à refaire).
pub(super) fn appliquer_coup(
    temps: Res<Time>,
    palettes: Res<PalettesNature>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
    mut coups: ResMut<CoupsNature>,
    mut source: ResMut<mcf_monde::rendu::nature::SourceNature>,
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
    let rayon = edition.nature_rayon.clamp(RAYON_MIN_M, RAYON_MAX_M);
    // Gomme : pleine force (E6 point 2). Le centre du disque est vidé au premier contact ; les plantes de tout le
    // disque quittent l'écran à cette image. La gomme a un bord net (`CoucheDensite::peindre`) : aucune
    // plante ne revient dans le disque à la régénération. Avec le débit,
    // il fallait ~0,7 s d'appui pour vider le centre, plus le temps de régénération.
    let gomme = biome.is_none();
    let force = if gomme {
        1.0
    } else {
        (edition.nature_debit * 8.0 * dt).clamp(0.01, 1.0)
    };
    match projet.carte.peindre_nature(biome, p, rayon, force) {
        Ok(_) => {
            // Gomme : les chunks à refaire vont jusqu'à la marge de la gomme (densité changée au-delà du rayon).
            let portee = if gomme { portee_gomme(rayon) } else { rayon };
            coups.0.push((p, portee));
            if gomme {
                // Toutes les plantes dont le pied est dans le disque gommé, quel que soit le rayon (exigence de
                // Boss, E6 point 2).
                source.effacer_tout_de_suite(p, rayon);
            }
        }
        Err(e) => projet.echec(e),
    }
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
    ui.label(
        egui::RichText::new(format!(
            "rendu : {} entités proches · {} lots ({} instances) · {} modèles",
            grouper(b.couches.iter().map(|c| c.entites_proches).sum::<usize>() as u64),
            grouper(b.couches.iter().map(|c| c.lots).sum::<usize>() as u64),
            grouper(b.couches.iter().map(|c| c.instances_lots).sum::<usize>() as u64),
            b.modeles,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Le cercle de la gomme et le coup prennent la même marge que la densité (`MARGE_GOMME_M`).
    #[test]
    fn portee_de_la_gomme_depuis_la_constante() {
        let marge = f64::from(mcf_vegetation::densite::MARGE_GOMME_M);
        for r in [RAYON_MIN_M, 3.0, 30.0, RAYON_MAX_M] {
            assert_eq!(portee_gomme(r), r + marge);
        }
        assert!((marge - 4.0 * std::f64::consts::SQRT_2).abs() < 1e-5);
    }
}

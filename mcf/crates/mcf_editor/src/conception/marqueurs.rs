//! Pack de marqueurs (icônes blanches recolorées à l'affichage) : catalogue `assets/marqueurs/catalogue.json` et
//! atlas `assets/marqueurs/atlas.png`, copiés depuis le pack de MCF Studio par `tools/marqueurs_pack.py`.
//!
//! Le catalogue est lu avec des bornes (taille du fichier, nombre d'icônes, rectangles dans l'atlas) : une icône
//! inconnue d'une carte s'affiche avec l'icône par défaut, sans empêcher d'ouvrir la carte.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_egui::{EguiTextureHandle, EguiUserTextures, egui};
use mcf_carte::pack_marqueurs::{Fichier, lire};

use super::bibliotheque::racine_assets;

const FICHIER: &str = "marqueurs/catalogue.json";
const ATLAS: &str = "marqueurs/atlas.png";

/// Une icône du pack.
#[derive(Debug, Clone)]
pub struct Icone {
    /// Identifiant (enregistré dans la carte).
    pub id: String,
    /// Nom affiché (proposé comme nom du marqueur).
    pub nom: String,
    /// Catégorie (identifiant).
    pub categorie: String,
    /// Rectangle dans l'atlas (coordonnées de texture 0–1).
    pub uv: egui::Rect,
}

/// Catalogue du pack et texture de l'atlas pour egui.
#[derive(Resource, Default)]
pub struct CatalogueMarqueurs {
    /// Catégories `(identifiant, nom)`, dans l'ordre du pack.
    pub categories: Vec<(String, String)>,
    /// Icônes, dans l'ordre du pack.
    pub icones: Vec<Icone>,
    index: HashMap<String, usize>,
    /// Texture de l'atlas (enregistrée auprès d'egui au démarrage).
    pub texture: Option<egui::TextureId>,
}

impl CatalogueMarqueurs {
    /// Icône d'identifiant `id`, sinon l'icône par défaut (sinon la première).
    pub fn icone(&self, id: &str) -> Option<&Icone> {
        self.index
            .get(id)
            .or_else(|| self.index.get(mcf_carte::paysage::ICONE_DEFAUT))
            .and_then(|&i| self.icones.get(i))
            .or_else(|| self.icones.first())
    }
}

/// Couleur proposée pour une catégorie du pack (sRGB).
pub fn couleur_categorie(categorie: &str) -> [u8; 3] {
    match categorie {
        "services" => [70, 130, 235],
        "commerces" => [240, 130, 40],
        "vehicules" => [160, 165, 180],
        "logements" => [210, 175, 120],
        "ressources" => [110, 185, 70],
        "process" => [185, 120, 70],
        "loisirs" => [190, 95, 215],
        "activites" => [235, 195, 40],
        _ => mcf_carte::paysage::COULEUR_DEFAUT,
    }
}

/// Teintes rapides proposées à côté du sélecteur de couleur.
const PALETTE: [[u8; 3]; 10] = [
    [240, 200, 40],
    [235, 120, 40],
    [220, 50, 40],
    [230, 80, 160],
    [160, 90, 220],
    [60, 110, 230],
    [60, 190, 220],
    [60, 190, 90],
    [150, 105, 60],
    [245, 245, 245],
];

fn construire(f: Fichier) -> Result<CatalogueMarqueurs, String> {
    f.valider()?;
    let (aw, ah) = (f.atlas[0] as f32, f.atlas[1] as f32);
    let mut c = CatalogueMarqueurs {
        categories: f.categories.into_iter().map(|x| (x.id, x.nom)).collect(),
        ..default()
    };
    for i in f.icones {
        c.index.insert(i.id.clone(), c.icones.len());
        c.icones.push(Icone {
            id: i.id,
            nom: i.nom,
            categorie: i.categorie,
            uv: egui::Rect::from_min_max(
                egui::pos2(i.x as f32 / aw, i.y as f32 / ah),
                egui::pos2((i.x + i.l) as f32 / aw, (i.y + i.h) as f32 / ah),
            ),
        });
    }
    Ok(c)
}

pub struct MarqueursPlugin;

impl Plugin for MarqueursPlugin {
    fn build(&self, app: &mut App) {
        let catalogue = lire(&racine_assets().join(FICHIER))
            .and_then(construire)
            .unwrap_or_else(|e| {
                warn!("pack de marqueurs indisponible : {e}");
                CatalogueMarqueurs::default()
            });
        app.insert_resource(catalogue).add_systems(
            OnEnter(crate::moteur::Module::Carte),
            enregistrer_atlas.in_set(crate::moteur::Preparation::Principale),
        );
    }
}

fn enregistrer_atlas(
    assets: Res<AssetServer>,
    mut textures: ResMut<EguiUserTextures>,
    mut catalogue: ResMut<CatalogueMarqueurs>,
) {
    if catalogue.icones.is_empty() {
        return;
    }
    let h: Handle<Image> = assets.load(ATLAS);
    catalogue.texture = Some(textures.add_image(EguiTextureHandle::Strong(h)));
}

fn couleur32(c: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(c[0], c[1], c[2])
}

/// Dessine l'icône `id` teinte de `couleur` dans `rect` (rien si le pack manque).
pub fn peindre(
    peintre: &egui::Painter,
    catalogue: &CatalogueMarqueurs,
    id: &str,
    rect: egui::Rect,
    couleur: [u8; 3],
) {
    if let (Some(t), Some(i)) = (catalogue.texture, catalogue.icone(id)) {
        peintre.image(t, rect, i.uv, couleur32(couleur));
    }
}

/// État du sélecteur (recherche, famille affichée).
#[derive(Default, Clone)]
pub struct Selecteur {
    /// Texte cherché dans les noms et identifiants.
    pub recherche: String,
    /// Catégorie affichée (`None` : toutes).
    pub categorie: Option<String>,
}

/// Sélecteur d'icône et de couleur. Renvoie `(icône changée, couleur changée)`.
pub fn choisir(
    ui: &mut egui::Ui,
    catalogue: &CatalogueMarqueurs,
    etat: &mut Selecteur,
    icone: &mut String,
    couleur: &mut [u8; 3],
) -> (bool, bool) {
    let (mut icone_changee, mut couleur_changee) = (false, false);
    if catalogue.icones.is_empty() {
        ui.label(egui::RichText::new("Pack de marqueurs absent (tools/marqueurs_pack.py).").weak());
        return (false, false);
    }
    // Couleur : sélecteur libre et teintes rapides.
    ui.horizontal_wrapped(|ui| {
        ui.label("Couleur");
        couleur_changee |= ui.color_edit_button_srgb(couleur).changed();
        for c in PALETTE {
            let (r, rep) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::click());
            ui.painter().rect_filled(r, 3.0, couleur32(c));
            if *couleur == c {
                ui.painter().rect_stroke(
                    r,
                    3.0,
                    egui::Stroke::new(2.0, egui::Color32::WHITE),
                    egui::StrokeKind::Outside,
                );
            }
            if rep.clicked() {
                *couleur = c;
                couleur_changee = true;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("🔍");
        ui.add(
            egui::TextEdit::singleline(&mut etat.recherche)
                .hint_text("chercher (police, garage…)")
                .desired_width(150.0),
        );
        let nom = etat
            .categorie
            .as_ref()
            .and_then(|c| catalogue.categories.iter().find(|(id, _)| id == c))
            .map_or("Toutes", |(_, n)| n.as_str());
        egui::ComboBox::from_id_salt("categorie_marqueur")
            .selected_text(nom)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut etat.categorie, None, "Toutes");
                for (id, n) in &catalogue.categories {
                    ui.selectable_value(&mut etat.categorie, Some(id.clone()), n);
                }
            });
    });
    let cherche = etat.recherche.trim().to_lowercase();
    let teinte = couleur32(*couleur);
    egui::ScrollArea::vertical()
        .id_salt("grille_marqueurs")
        .max_height(230.0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
                for i in catalogue.icones.iter().filter(|i| {
                    etat.categorie.as_ref().is_none_or(|c| *c == i.categorie)
                        && (cherche.is_empty()
                            || i.nom.to_lowercase().contains(&cherche)
                            || i.id.contains(&cherche))
                }) {
                    let choisi = *icone == i.id;
                    let (r, rep) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::click());
                    let fond = if choisi {
                        egui::Color32::from_rgb(70, 70, 80)
                    } else if rep.hovered() {
                        egui::Color32::from_rgb(50, 50, 58)
                    } else {
                        egui::Color32::from_rgb(30, 31, 36)
                    };
                    ui.painter().rect_filled(r, 4.0, fond);
                    if choisi {
                        ui.painter().rect_stroke(
                            r,
                            4.0,
                            egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 210, 40)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if let Some(t) = catalogue.texture {
                        ui.painter().image(t, r.shrink(4.0), i.uv, teinte);
                    }
                    if rep.on_hover_text(&i.nom).clicked() {
                        *icone = i.id.clone();
                        icone_changee = true;
                    }
                }
            });
        });
    if let Some(i) = catalogue.icone(icone) {
        ui.label(egui::RichText::new(format!("Icône : {}", i.nom)).small());
    }
    (icone_changee, couleur_changee)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_livre_valide() {
        let c = lire(&racine_assets().join(FICHIER))
            .and_then(construire)
            .expect("catalogue du pack");
        assert!(c.icones.len() >= 200, "{} icônes", c.icones.len());
        assert!(
            c.icone(mcf_carte::paysage::ICONE_DEFAUT)
                .is_some_and(|i| i.id == mcf_carte::paysage::ICONE_DEFAUT)
        );
        for id in [
            "services_police",
            "services_pompiers",
            "loisirs_grotte",
            "loisirs_cascade",
        ] {
            assert_eq!(c.icone(id).map(|i| i.id.as_str()), Some(id));
        }
        assert!(c.icone("inconnue").is_some(), "repli sur l'icône par défaut");
    }
}

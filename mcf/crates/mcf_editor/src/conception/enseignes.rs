//! Enseignes par instance : texte et couleurs, matériaux déclarés dans la fiche du bâtiment.

use std::collections::HashMap;

use bevy::{
    asset::RenderAssetUsages,
    gltf::GltfMaterialName,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use bevy_egui::{EguiContexts, egui};
use mcf_carte::{Batiment, Id, batiments::Enseigne};
use mcf_meteo::materiau_meteo::MateriauMeteo;

use super::{Edition, Projet, modeles::Catalogue};

#[derive(Component, Clone)]
pub struct EnseigneModele {
    pub materiaux: Vec<String>,
    pub choix: Option<Enseigne>,
}

#[derive(Component)]
pub struct Originale(Handle<MateriauMeteo>);

#[derive(Component)]
pub struct Appliquee(Option<Enseigne>);

#[derive(Resource, Default)]
pub struct Variantes(HashMap<(AssetId<MateriauMeteo>, Enseigne), Handle<MateriauMeteo>>);

pub fn inspecteur(
    ui: &mut egui::Ui,
    projet: &mut Projet,
    edition: &mut Edition,
    catalogue: &Catalogue,
    id: Id,
    b: &Batiment,
) {
    let Some(m) = &b.modele else { return };
    if !catalogue
        .fiche(&m.fiche)
        .is_some_and(|f| !f.materiaux_enseigne.is_empty())
    {
        return;
    }
    if edition.enseigne_saisie.as_ref().is_none_or(|(i, _)| *i != id) {
        edition.enseigne_saisie = Some((id, m.enseigne.clone().unwrap_or_default()));
    }
    let Some((_, e)) = &mut edition.enseigne_saisie else {
        return;
    };
    ui.separator();
    ui.strong("Enseigne du commerce");
    ui.add_enabled_ui(!b.verrou, |ui| {
        egui::ComboBox::from_label("Modèle d’enseigne")
            .selected_text("Choisir un nom et des couleurs…")
            .show_ui(ui, |ui| {
                for (nom, fond) in [
                    ("SUPÉRETTE", [22, 90, 54]),
                    ("MARCHÉ LOCAL", [150, 52, 33]),
                    ("COMPTOIR DU PORT", [20, 66, 104]),
                    ("MCF MARCHÉ", [110, 63, 135]),
                ] {
                    if ui.selectable_label(e.texte == nom, nom).clicked() {
                        *e = Enseigne {
                            texte: nom.into(),
                            fond,
                            ..default()
                        };
                    }
                }
            });
        ui.add(egui::TextEdit::singleline(&mut e.texte).char_limit(40));
        ui.horizontal(|ui| {
            ui.label("Fond");
            ui.color_edit_button_srgb(&mut e.fond);
            ui.label("Lettres");
            ui.color_edit_button_srgb(&mut e.lettres);
        });
        let appliquer = ui.button("Appliquer l’enseigne").clicked();
        let originale = ui.button("Rétablir l’enseigne d’origine").clicked();
        if appliquer || originale {
            let choix = if originale { None } else { Some(e.clone()) };
            let r = projet.carte.modifier("Choisir l’enseigne", |tx| {
                let modele = tx
                    .batiment(id)
                    .and_then(|b| b.modele.as_mut())
                    .ok_or("Bâtiment introuvable")?;
                modele.enseigne = choix;
                Ok(())
            });
            projet.resultat(r, |()| "Enseigne mise à jour.".into());
        }
    });
}

/// Rasterise les glyphes de la police déjà utilisée par l'éditeur, sans nouvelle dépendance ni fichier externe.
fn pixels(ctx: &egui::Context, e: &Enseigne, largeur: u32, hauteur: u32) -> Vec<u8> {
    let (galley, atlas) = ctx.fonts_mut(|f| {
        let g = f.layout_no_wrap(
            e.texte.clone(),
            egui::FontId::proportional(160.0),
            egui::Color32::WHITE,
        );
        (g, f.image())
    });
    let (l, h) = (largeur as usize, hauteur as usize);
    let mut image = vec![0u8; l * h * 4];
    for (i, p) in image.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % l, i / l);
        let bord = x < l / 100 || x >= l - l / 100 || y < h / 20 || y >= h - h / 20;
        p.copy_from_slice(&[
            if bord { e.lettres[0] } else { e.fond[0] },
            if bord { e.lettres[1] } else { e.fond[1] },
            if bord { e.lettres[2] } else { e.fond[2] },
            255,
        ]);
    }
    let echelle = (largeur as f32 * 0.88 / galley.size().x.max(1.0))
        .min(hauteur as f32 * 0.75 / galley.size().y.max(1.0));
    let decal = egui::vec2(
        (largeur as f32 - galley.size().x * echelle) * 0.5,
        (hauteur as f32 - galley.size().y * echelle) * 0.5,
    );
    for ligne in &galley.rows {
        for quad in ligne.visuals.mesh.vertices.as_chunks::<4>().0.iter() {
            let mut a = egui::Pos2::new(f32::INFINITY, f32::INFINITY);
            let mut b = egui::Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
            let mut ua = a;
            let mut ub = b;
            for v in quad {
                a = a.min(v.pos);
                b = b.max(v.pos);
                ua = ua.min(v.uv);
                ub = ub.max(v.uv);
            }
            let debut = (a.to_vec2() + ligne.pos.to_vec2()) * echelle + decal;
            let fin = (b.to_vec2() + ligne.pos.to_vec2()) * echelle + decal;
            for y in (debut.y.floor().max(0.0) as usize)..(fin.y.ceil().max(0.0) as usize).min(h) {
                for x in (debut.x.floor().max(0.0) as usize)..(fin.x.ceil().max(0.0) as usize).min(l) {
                    let u = (x as f32 + 0.5 - debut.x) / (fin.x - debut.x).max(0.001);
                    let v = (y as f32 + 0.5 - debut.y) / (fin.y - debut.y).max(0.001);
                    let tx = (ua.x + (ub.x - ua.x) * u).max(0.0) as usize;
                    let ty = (ua.y + (ub.y - ua.y) * v).max(0.0) as usize;
                    if tx >= atlas.size[0] || ty >= atlas.size[1] {
                        continue;
                    }
                    let alpha = f32::from(atlas.pixels[ty * atlas.size[0] + tx].a()) / 255.0;
                    let debut_pixel = (y * l + x) * 4;
                    for (canal, &lettre) in image[debut_pixel..debut_pixel + 3]
                        .iter_mut()
                        .zip(&e.lettres[..3])
                    {
                        *canal =
                            (f32::from(*canal) * (1.0 - alpha) + f32::from(lettre) * alpha).round() as u8;
                    }
                }
            }
        }
    }
    image
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn personnaliser(
    mut ctx: EguiContexts,
    mut commands: Commands,
    racines: Query<&EnseigneModele>,
    modifies: Query<Entity, Changed<EnseigneModele>>,
    nouveaux: Query<Entity, (With<GltfMaterialName>, Changed<MeshMaterial3d<MateriauMeteo>>)>,
    parents: Query<&ChildOf>,
    morceaux: Query<(
        Entity,
        &GltfMaterialName,
        &MeshMaterial3d<MateriauMeteo>,
        Option<&Originale>,
        Option<&Appliquee>,
    )>,
    mut images: ResMut<Assets<Image>>,
    mut materiaux: ResMut<Assets<MateriauMeteo>>,
    mut variantes: ResMut<Variantes>,
) -> Result {
    let ctx = ctx.ctx_mut()?;
    // Au repos, seules les primitives nouvellement chargées / converties sont examinées. Éviter de
    // parcourir les maillages et leurs ancêtres de toute une ville à chaque image.
    let candidats: Vec<_> = if modifies.is_empty() {
        nouveaux.iter().collect()
    } else {
        morceaux.iter().map(|(e, ..)| e).collect()
    };
    for entite in candidats {
        let Ok((entite, nom, mat, originale, appliquee)) = morceaux.get(entite) else {
            continue;
        };
        let Some(choix) = parents.iter_ancestors(entite).find_map(|p| racines.get(p).ok()) else {
            continue;
        };
        if !choix.materiaux.contains(&nom.0) || appliquee.is_some_and(|a| a.0 == choix.choix) {
            continue;
        }
        let source = originale.map_or_else(|| mat.0.clone(), |o| o.0.clone());
        let voulu = if let Some(enseigne) = &choix.choix {
            let cle = (source.id(), enseigne.clone());
            if let Some(h) = variantes.0.get(&cle) {
                h.clone()
            } else {
                let Some(mut m) = materiaux.get(&source).cloned() else {
                    continue;
                };
                let dimensions = m
                    .base
                    .base_color_texture
                    .as_ref()
                    .and_then(|h| images.get(h))
                    .map(|i| (i.width().clamp(64, 2048), i.height().clamp(32, 2048)))
                    .unwrap_or((2048, 256));
                let data = pixels(ctx, enseigne, dimensions.0, dimensions.1);
                let chaine = super::textures::mipmaps(&data, dimensions.0, dimensions.1, true);
                let mut image = Image::new(
                    Extent3d {
                        width: dimensions.0,
                        height: dimensions.1,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    data,
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::default(),
                );
                if let Some((data, niveaux)) = chaine {
                    image.data = Some(data);
                    image.texture_descriptor.mip_level_count = niveaux;
                }
                let texture = images.add(image);
                m.base.base_color = Color::WHITE;
                m.base.base_color_texture = Some(texture.clone());
                if m.base.emissive_texture.is_some() {
                    m.base.emissive_texture = Some(texture);
                }
                let h = materiaux.add(m);
                if variantes.0.len() > 128 {
                    variantes.0.clear();
                }
                variantes.0.insert(cle, h.clone());
                h
            }
        } else {
            source.clone()
        };
        commands
            .entity(entite)
            .insert((MeshMaterial3d(voulu), Appliquee(choix.choix.clone())));
        if originale.is_none() {
            commands.entity(entite).insert(Originale(source));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_lettres_sont_rasterisees_et_les_enseignes_distinctes() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::polices::definitions());
        ctx.begin_pass(egui::RawInput::default());
        let a = pixels(&ctx, &Enseigne::default(), 512, 64);
        let b = pixels(
            &ctx,
            &Enseigne {
                texte: "MCF MARCHÉ".into(),
                ..default()
            },
            512,
            64,
        );
        assert_ne!(a, b);
        let blancs = a
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(i, p)| i % 512 > 50 && i % 512 < 460 && i / 512 > 10 && i / 512 < 54 && p[0] > 200)
            .count();
        assert!(blancs > 100, "lettres absentes : {blancs}");
        let mut sortie = ctx.end_pass();
        sortie.textures_delta.clear();
    }
}

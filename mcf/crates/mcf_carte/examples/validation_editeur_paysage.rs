//! Carte d'essai neuve : enseignes, lit limité, cascade A/B, tunnel et plateau sous-marin.

use mcf_carte::{
    Carte, Manifeste,
    batiments::Enseigne,
    catalogue::CatalogueBatiments,
    paysage::{Cascade, GenreSouterrain},
};

fn main() -> Result<(), String> {
    let sortie = std::env::args().nth(1).ok_or("Dossier neuf attendu")?;
    let mut m = Manifeste::nouveau("validation_paysage", 1024.0);
    m.niveau_eau_m = Some(0.0);
    let mut c = Carte::nouvelle(m)?;
    for z in 0..c.relief.nz {
        for x in 0..c.relief.nx {
            let p = c.relief.position(x, z);
            let cote = ((p[0] + 32.0) / 64.0).clamp(0.0, 1.0);
            let colline = 20.0 * (-((p[0] - 180.0) / 50.0).powi(2) - (p[1] / 50.0).powi(2)).exp();
            c.relief.h[z * c.relief.nx + x] = (-10.0 + 10.0 * cote + colline) as f32;
        }
    }
    let catalogue =
        CatalogueBatiments::lire(include_str!("../../mcf_editor/assets/batiments/catalogue.json"))?;
    let fiche = catalogue.fiche("superette").ok_or("Supérette absente")?;
    c.poser_modele(fiche, [80.0, -90.0], 0.0, None)?;
    let commerce = c.poser_modele(fiche, [110.0, -90.0], 0.0, None)?;
    c.modifier("Enseigne", |tx| {
        tx.batiment(commerce)
            .and_then(|b| b.modele.as_mut())
            .ok_or("Bâtiment absent")?
            .enseigne = Some(Enseigne {
            texte: "MCF MARCHÉ".into(),
            fond: [110, 63, 135],
            ..Default::default()
        });
        Ok(())
    })?;
    c.tracer_riviere(&[[60.0, 0.0], [300.0, 0.0]], 6.0, 2.0)?;
    let r = c.tracer_riviere(&[[180.0, 0.0], [180.0, 130.0], [100.0, 200.0]], 6.0, 2.0)?;
    c.modifier("Cascade A/B", |tx| {
        tx.paysage()
            .rivieres
            .get_mut(&r)
            .ok_or("Rivière absente")?
            .cascades
            .push(Cascade {
                distance_m: 30.0,
                fin_m: Some(45.0),
                niveau_amont_m: Some(14.0),
                hauteur_m: 5.0,
            });
        Ok(())
    })?;
    c.creuser_grotte(
        &[[110.0, 0.0], [250.0, 0.0]],
        GenreSouterrain::Tunnel,
        (6.0, 4.0),
        None,
    )?;
    c.enregistrer(Some(std::path::Path::new(&sortie)))?;
    println!("Carte d'essai enregistrée : {sortie}");
    Ok(())
}

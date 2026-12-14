//! Outil Mesurer (lot S3, `mcf/docs/mesurer-editeur.md`) : calculs purs d'une polyligne de mesure — distance au sol
//! et suivant le terrain, dénivelé, montée et descente cumulées, pente moyenne, surface du polygone fermé.
//!
//! Rien n'est écrit dans la carte. Calcul en `f64` ; la distance suivant le terrain est échantillonnée (pas de 1 m,
//! agrandi pour rester sous [`MAX_ECHANTILLONS`]).

use mcf_geo::{P2, polygone};

/// Échantillons de terrain au plus pour une mesure (coût par image borné).
pub const MAX_ECHANTILLONS: usize = 20_000;
/// Pas d'échantillonnage du terrain (m), avant agrandissement.
pub const PAS_M: f64 = 1.0;

/// Surface du polygone fermé par les points de mesure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Surface {
    /// Aire (m²) d'un polygone simple.
    Valide(f64),
    /// Les bords se croisent : pas de chiffre (il serait faux).
    Invalide,
}

/// Résultat d'une mesure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mesure {
    /// Longueur au sol, en projection horizontale (m).
    pub distance_2d: f64,
    /// Longueur suivant le terrain (m).
    pub distance_3d: f64,
    /// Altitude du dernier point moins celle du premier (m).
    pub denivele: f64,
    /// Montée cumulée (m, positive).
    pub montee: f64,
    /// Descente cumulée (m, positive).
    pub descente: f64,
    /// Pente moyenne (dénivelé / distance au sol, en %) ; `None` sans distance.
    pub pente_pct: Option<f64>,
    /// Surface, dès 3 points.
    pub surface: Option<Surface>,
}

/// Mesure de la polyligne `points` sur le terrain `hauteur`. Points non finis : ignorés.
pub fn mesurer(points: &[P2], hauteur: impl Fn(P2) -> f64) -> Mesure {
    let pts: Vec<P2> = points
        .iter()
        .copied()
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .collect();
    let distance_2d: f64 = pts.windows(2).map(|w| mcf_geo::distance(w[0], w[1])).sum();
    let pas = if distance_2d / PAS_M > MAX_ECHANTILLONS as f64 {
        distance_2d / MAX_ECHANTILLONS as f64
    } else {
        PAS_M
    };
    let (mut distance_3d, mut montee, mut descente) = (0.0, 0.0, 0.0);
    for w in pts.windows(2) {
        let longueur = mcf_geo::distance(w[0], w[1]);
        let n = ((longueur / pas).ceil() as usize).max(1);
        let mut avant = (w[0], hauteur(w[0]));
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let q = [
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
            ];
            let h = hauteur(q);
            let dh = h - avant.1;
            distance_3d += (mcf_geo::distance(avant.0, q).powi(2) + dh * dh).sqrt();
            if dh > 0.0 {
                montee += dh;
            } else {
                descente -= dh;
            }
            avant = (q, h);
        }
    }
    let denivele = match (pts.first(), pts.last()) {
        (Some(a), Some(b)) if pts.len() >= 2 => hauteur(*b) - hauteur(*a),
        _ => 0.0,
    };
    let surface = (pts.len() >= 3).then(|| {
        if polygone::est_simple(&pts) {
            Surface::Valide(polygone::aire(&pts))
        } else {
            Surface::Invalide
        }
    });
    Mesure {
        distance_2d,
        distance_3d,
        denivele,
        montee,
        descente,
        pente_pct: (distance_2d > 1e-9).then(|| denivele / distance_2d * 100.0),
        surface,
    }
}

/// Longueur lisible : m sous 1 km (1 décimale), sinon km (2 décimales).
pub fn format_longueur(m: f64) -> String {
    if m.abs() < 1000.0 {
        format!("{m:.1} m")
    } else {
        format!("{:.2} km", m / 1000.0)
    }
}

/// Surface lisible : m² sous 1 ha, sinon ha (2 décimales).
pub fn format_surface(m2: f64) -> String {
    if m2 < 10_000.0 {
        format!("{m2:.0} m²")
    } else {
        format!("{:.2} ha", m2 / 10_000.0)
    }
}

/// Points mesurés, avec le point visé par le curseur si la mesure n'est pas figée (aimant compris).
fn points_affiches(edition: &super::Edition) -> Vec<P2> {
    let mut pts = edition.points.clone();
    if let Some((p, _)) = edition.curseur
        && !pts.is_empty()
        && !edition.mesure_figee
    {
        pts.push(edition.aimant_vise.map_or(p, |(a, _)| a.point));
    }
    pts
}

/// Lignes de texte du résultat (panneau et bulle).
pub fn lignes(m: &Mesure) -> Vec<String> {
    let mut l = vec![
        format!("Distance au sol : {}", format_longueur(m.distance_2d)),
        format!("Suivant le terrain : {}", format_longueur(m.distance_3d)),
        format!(
            "Dénivelé : {:+.1} m (montée {:.1} m, descente {:.1} m)",
            m.denivele, m.montee, m.descente
        ),
    ];
    if let Some(p) = m.pente_pct {
        l.push(format!("Pente moyenne : {p:+.1} %"));
    }
    match m.surface {
        Some(Surface::Valide(a)) => l.push(format!("Surface : {}", format_surface(a))),
        Some(Surface::Invalide) => l.push("Surface : invalide (les bords se croisent)".into()),
        None => {}
    }
    l
}

/// Mesure en cours (cache : recalculée seulement quand un point ou le curseur bouge).
#[derive(Default)]
pub struct Cache {
    points: Vec<P2>,
    mesure: Option<Mesure>,
}

/// Mesure actuelle de l'outil Mesurer, `None` sans au moins 2 points.
pub fn actuelle(edition: &super::Edition, projet: &mut super::Projet, cache: &mut Cache) -> Option<Mesure> {
    if edition.outil != super::Outil::Mesurer {
        return None;
    }
    let pts = points_affiches(edition);
    if pts.len() < 2 {
        return None;
    }
    if pts != cache.points || cache.mesure.is_none() {
        let terrain = &projet.carte.derive().terrain;
        cache.mesure = Some(mesurer(&pts, |q| terrain.hauteur(q)));
        cache.points = pts;
    }
    cache.mesure
}

/// Bulle du résultat près du curseur (couche egui au premier plan, comme le rectangle de sélection).
pub fn afficher(
    mut contexts: bevy_egui::EguiContexts,
    edition: bevy::prelude::Res<super::Edition>,
    mut projet: bevy::prelude::ResMut<super::Projet>,
    fenetre: bevy::prelude::Single<&bevy::prelude::Window, bevy::prelude::With<bevy::window::PrimaryWindow>>,
    mut cache: bevy::prelude::Local<Cache>,
) -> bevy::prelude::Result {
    let Some(m) = actuelle(
        &edition,
        bevy::ecs::change_detection::DetectChangesMut::bypass_change_detection(&mut projet),
        &mut cache,
    ) else {
        return Ok(());
    };
    let Some(c) = fenetre.cursor_position() else {
        return Ok(());
    };
    use bevy_egui::egui;
    let ctx = contexts.ctx_mut()?;
    let peintre = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("mesure"),
    ));
    let texte = lignes(&m).join("\n");
    let galerie = peintre.layout_no_wrap(texte, egui::FontId::proportional(13.0), egui::Color32::WHITE);
    let coin = egui::pos2(c.x + 18.0, c.y + 18.0);
    let fond = egui::Rect::from_min_size(coin, galerie.size()).expand(6.0);
    peintre.rect_filled(fond, 4.0, egui::Color32::from_rgba_unmultiplied(12, 16, 22, 220));
    peintre.galley(coin, galerie, egui::Color32::WHITE);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_plat_distance_et_surface() {
        let carre = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
        let m = mesurer(&carre, |_| 5.0);
        assert!((m.distance_2d - 300.0).abs() < 1e-9);
        assert!((m.distance_3d - 300.0).abs() < 1e-9);
        assert_eq!(m.denivele, 0.0);
        assert_eq!((m.montee, m.descente), (0.0, 0.0));
        assert_eq!(m.surface, Some(Surface::Valide(10_000.0)));
    }

    #[test]
    fn pente_connue() {
        // Pente de 10 % sur 200 m : 20 m de montée, distance suivant le terrain = √(200² + 20²).
        let m = mesurer(&[[0.0, 0.0], [200.0, 0.0]], |p| p[0] * 0.1);
        assert!((m.denivele - 20.0).abs() < 1e-9);
        assert!((m.montee - 20.0).abs() < 1e-9);
        assert!(m.descente.abs() < 1e-9);
        assert!((m.pente_pct.expect("pente") - 10.0).abs() < 1e-9);
        assert!((m.distance_3d - (200.0f64.powi(2) + 400.0).sqrt()).abs() < 1e-6);
        assert_eq!(m.surface, None);
    }

    #[test]
    fn bosse_montee_et_descente() {
        // Aller-retour sur une bosse : dénivelé nul, mais 10 m de montée et 10 m de descente.
        let m = mesurer(&[[0.0, 0.0], [100.0, 0.0]], |p| 10.0 - (p[0] - 50.0).abs() / 5.0);
        assert!(m.denivele.abs() < 1e-9);
        assert!((m.montee - 10.0).abs() < 1e-6);
        assert!((m.descente - 10.0).abs() < 1e-6);
    }

    #[test]
    fn polygone_croise_sans_chiffre() {
        let noeud_papillon = [[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]];
        assert_eq!(mesurer(&noeud_papillon, |_| 0.0).surface, Some(Surface::Invalide));
    }

    #[test]
    fn cas_limites() {
        let vide = mesurer(&[], |_| 0.0);
        assert_eq!(
            (vide.distance_2d, vide.denivele, vide.pente_pct),
            (0.0, 0.0, None)
        );
        let un = mesurer(&[[3.0, 4.0]], |_| 7.0);
        assert_eq!((un.distance_2d, un.denivele), (0.0, 0.0));
        let nan = mesurer(&[[f64::NAN, 0.0], [0.0, 0.0], [3.0, 4.0]], |_| 0.0);
        assert!((nan.distance_2d - 5.0).abs() < 1e-12);
    }

    #[test]
    fn longue_mesure_bornee() {
        // 100 km : le pas grandit pour rester sous MAX_ECHANTILLONS appels au terrain.
        let appels = std::cell::Cell::new(0usize);
        let m = mesurer(&[[0.0, 0.0], [100_000.0, 0.0]], |_| {
            appels.set(appels.get() + 1);
            0.0
        });
        assert!((m.distance_3d - 100_000.0).abs() < 1e-6);
        assert!(appels.get() <= MAX_ECHANTILLONS + 4, "{}", appels.get());
    }

    #[test]
    fn formats() {
        assert_eq!(format_longueur(12.34), "12.3 m");
        assert_eq!(format_longueur(1500.0), "1.50 km");
        assert_eq!(format_surface(250.0), "250 m²");
        assert_eq!(format_surface(25_000.0), "2.50 ha");
    }
}

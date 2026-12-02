//! Chutes d'eau autour du pont : la lame qui passe le pavois quand la vague embarque, et les filets qui tombent des
//! sabords de décharge jusqu'à la mer.
//!
//! Le débordement (eau du pont qui repasse le pavois vers la mer) n'est pas dessiné : il n'arrive que pont noyé
//! au-dessus du pavois, état à éviter par la physique (poids de l'eau embarquée), et une nappe lisse du pavois à la
//! mer se lit comme un panneau gris.
//!
//! Calcul pur, dans le repère du navire, d'après les débits de [`EauPont`] (une lame par mètre de bord et par côté,
//! comme les lectures de la mer) ; `rendu.rs` les dessine en rubans et y sème des embruns.
//! - Trajectoire balistique : vitesse de sortie horizontale (dans le plan du navire perpendiculaire à la verticale),
//!   pesanteur le long de la verticale réelle (le navire gîte : le filet tombe droit, pas le long du flanc).
//! - **Le filet ne traverse jamais la coque** : avec un profil ([`ProfilCoque`]), chaque point est repoussé hors
//!   de la section à sa hauteur ; une coque à rentrée (plus large à la flottaison qu'au pont) est longée.

use bevy::prelude::*;
use mcf_meteo::ProfilCoque;

use crate::eau_pont::{ECHANTILLON_BORD, EauPont, PAS_M};

/// Pesanteur (m/s²).
const G: f32 = 9.81;
/// Points le long d'une lame.
pub const POINTS_LAME: usize = 10;
/// Débit (m³/s) sous lequel rien ne tombe de visible.
const DEBIT_MIN: f32 = 0.002;
/// Débit (m³/s, par mètre de bord) d'une lame pleine (opacité 1) : sabords sous 5 cm d'eau.
const DEBIT_PLEIN_FILET: f32 = 0.05;
/// Débit (m³/s, par mètre de bord) d'une lame pleine par-dessus le pavois : mer 15 cm au-dessus.
const DEBIT_PLEIN_PAVOIS: f32 = 0.2;
/// Largeur d'un sabord de décharge (m).
const LARGEUR_SABORD: f32 = 0.35;
/// Un sabord de décharge toutes les `SABORDS_TOUS_LES` stations (2 m) : l'ouverture de tout le bord y est
/// regroupée.
const SABORDS_TOUS_LES: usize = 2 * ECHANTILLON_BORD;
/// Écart entre un filet et le flanc (m).
const DECOLLEMENT: f32 = 0.06;

/// Une nappe d'eau qui tombe (repère du navire).
#[derive(Debug, Clone, PartialEq)]
pub struct Lame {
    /// Ligne médiane, du départ à l'arrivée ([`POINTS_LAME`] points).
    pub points: Vec<Vec3>,
    /// Largeur (m), le long de l'axe X du navire.
    pub largeur: f32,
    /// Épaisseur apparente, 0 à 1.
    pub force: f32,
    /// Filet de sabord (vers la mer) ; sinon lame qui passe le pavois vers le pont.
    pub vers_la_mer: bool,
}

/// Une station du bord (quelques mètres, un côté) : moyennes sur ses cases.
#[derive(Default)]
struct Station {
    tribord: bool,
    cases: f32,
    x: f32,
    z_bord: f32,
    y_pont: f32,
    eau: f32,
    pavois: f32,
    mer_pont: f32,
    mer_lue: f32,
    deverse: f32,
    vidange: f32,
}

impl Station {
    /// Hauteur de la mer sous le pont ; inconnue : 1,5 m.
    fn sous_pont(&self) -> f32 {
        if self.mer_lue > 0.0 {
            (-(self.mer_pont / self.mer_lue)).clamp(0.0, 6.0)
        } else {
            1.5
        }
    }
}

/// Cases du bord regroupées par `groupe` stations et par côté.
fn stations(eau: &EauPont, groupe: usize) -> Vec<Station> {
    let g = &eau.grille;
    let mut stations: std::collections::HashMap<(usize, bool), Station> = std::collections::HashMap::new();
    for (c, bord) in g.bord.iter().enumerate() {
        let (Some((cote, z_bord)), Some(y_pont)) = (*bord, g.pont[c]) else {
            continue;
        };
        let i = c % g.nx;
        let s = stations.entry((i / groupe, cote > 0.0)).or_default();
        s.tribord = cote > 0.0;
        s.cases += 1.0;
        s.x += g.centre(i, c / g.nx).x;
        s.z_bord += z_bord;
        s.y_pont += y_pont;
        s.eau += eau.h[c];
        s.pavois += g.pavois[i];
        if eau.mer_pont[c].is_finite() {
            s.mer_pont += eau.mer_pont[c];
            s.mer_lue += 1.0;
        }
        s.deverse += eau.deverse[c];
        s.vidange += eau.vidange[c];
    }
    stations
        .into_values()
        .map(|mut s| {
            let n = s.cases;
            s.x /= n;
            s.z_bord /= n;
            s.y_pont /= n;
            s.eau /= n;
            s.pavois /= n;
            s
        })
        .collect()
}

/// Lames de la dernière image. `haut` : la verticale dans le repère du navire.
pub fn lames(eau: &EauPont, haut: Vec3, profil: Option<&ProfilCoque>) -> Vec<Lame> {
    let haut = haut.normalize_or(Vec3::Y);
    let mut lames = Vec::new();
    // Filets des sabords de décharge (un tous les [`SABORDS_TOUS_LES`] stations) : sortent au ras du pont, à la
    // vitesse de l'orifice.
    for s in stations(eau, SABORDS_TOUS_LES) {
        let cote = if s.tribord { 1.0 } else { -1.0 };
        let sous_pont = s.sous_pont();
        // Pas de sabord là où la coque ne couvre pas toute sa largeur (étrave, tableau arrière) : il pendrait dans
        // le vide.
        let dans_la_coque = |dx: f32| profil.is_none_or(|p| p.demi_largeur(s.x + dx, s.y_pont) > 0.0);
        let couvert = dans_la_coque(-LARGEUR_SABORD) && dans_la_coque(LARGEUR_SABORD);
        if s.vidange > DEBIT_MIN && sous_pont > 0.05 && couvert {
            let par_m = s.vidange / (s.cases * PAS_M);
            let vitesse = (2.0 * G * s.eau.max(0.01)).sqrt();
            let depart = Vec3::new(s.x, s.y_pont + 0.04, s.z_bord);
            lames.push(Lame {
                points: trajectoire(depart, cote, vitesse, sous_pont + 0.04, haut, profil),
                largeur: LARGEUR_SABORD,
                force: (par_m / DEBIT_PLEIN_FILET).sqrt().clamp(0.0, 1.0),
                vers_la_mer: true,
            });
        }
    }
    for s in stations(eau, ECHANTILLON_BORD) {
        let cote = if s.tribord { 1.0 } else { -1.0 };
        let (x, z_bord, y_pont, eau_h, pavois) = (s.x, s.z_bord, s.y_pont, s.eau, s.pavois);
        let longueur = s.cases * PAS_M;
        // Par-dessus le pavois : la lame d'eau a l'épaisseur critique d'un déversoir (`d = (q² / g)^(1/3)`) et sa
        // vitesse (`√(g d)`).
        if s.deverse > DEBIT_MIN {
            let par_m = s.deverse / longueur;
            let epaisseur = bevy::math::ops::cbrt(par_m * par_m / G);
            let vitesse = (G * epaisseur).sqrt();
            let depart = Vec3::new(x, pavois + epaisseur * 0.5, z_bord);
            // Vers l'intérieur, jusqu'à l'eau déjà sur le pont ; rien à longer (le pavois est derrière).
            let chute = (pavois - (y_pont + eau_h)).max(0.05);
            lames.push(Lame {
                points: trajectoire(depart, -cote, vitesse, chute, haut, None),
                // Lames voisines jointives : une vague qui passe le pavois sur 5 m fait une seule nappe.
                largeur: longueur * 1.05,
                force: (par_m / DEBIT_PLEIN_PAVOIS).sqrt().clamp(0.0, 1.0),
                vers_la_mer: false,
            });
        }
    }
    lames
}

/// Trajectoire depuis `depart`, lancée vers `sens` (±Z du navire) à `vitesse`, jusqu'à `chute` m plus bas le long
/// de la verticale. Hors de la coque si `profil` est donné.
fn trajectoire(
    depart: Vec3,
    sens: f32,
    vitesse: f32,
    chute: f32,
    haut: Vec3,
    profil: Option<&ProfilCoque>,
) -> Vec<Vec3> {
    let lance = Vec3::Z * sens;
    // Horizontale réelle : on retire la part verticale du lancer.
    let lance = (lance - haut * lance.dot(haut)).normalize_or(lance);
    let duree = (2.0 * chute.max(0.0) / G).sqrt();
    (0..POINTS_LAME)
        .map(|k| {
            let t = duree * k as f32 / (POINTS_LAME - 1) as f32;
            let mut p = depart + lance * vitesse * t - haut * (0.5 * G * t * t);
            if let Some(profil) = profil {
                let flanc = flanc_majore(profil, p.x, p.y);
                if flanc > 0.0 && p.z * sens < flanc + DECOLLEMENT {
                    p.z = sens * (flanc + DECOLLEMENT);
                }
            }
            p
        })
        .collect()
}

/// Demi-largeur de la coque près de `(x, y)`, majorée : le profil, interpolé entre ses stations, passe sous un
/// bordé bombé ; on prend le plus large des points voisins (une station, une hauteur de chaque côté).
fn flanc_majore(profil: &ProfilCoque, x: f32, y: f32) -> f32 {
    let dx = profil.x(1) - profil.x(0);
    let dy = profil.y(1) - profil.y(0);
    let mut flanc = 0.0f32;
    for ox in [-dx, 0.0, dx] {
        for oy in [-dy, 0.0, dy] {
            flanc = flanc.max(profil.demi_largeur(x + ox, y + oy));
        }
    }
    flanc
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::eau_pont::GrillePont;

    /// Pont plat de 10 × 3 m à y = 2, pavois à 3 m ; coque à rentrée : 1,5 m de demi-largeur au pont, 2 m à y = 0.
    fn navire() -> (Arc<GrillePont>, ProfilCoque) {
        let c = |x: f32, z: f32, y: f32| Vec3::new(x, y, z);
        let pont = vec![
            [c(-5.0, -1.5, 2.0), c(5.0, -1.5, 2.0), c(5.0, 1.5, 2.0)],
            [c(-5.0, -1.5, 2.0), c(5.0, 1.5, 2.0), c(-5.0, 1.5, 2.0)],
        ];
        let mut coque = Vec::new();
        for s in [-1.0, 1.0] {
            // Flanc : z = 2 en bas (y = 0), 1,5 au pont (y = 2), jusqu'au pavois (y = 3).
            let (b0, b1) = (c(-5.0, 2.0 * s, 0.0), c(5.0, 2.0 * s, 0.0));
            let (h0, h1) = (c(-5.0, 1.5 * s, 3.0), c(5.0, 1.5 * s, 3.0));
            coque.push([b0, b1, h1]);
            coque.push([b0, h1, h0]);
        }
        // Fond.
        coque.push([c(-5.0, -2.0, 0.0), c(5.0, -2.0, 0.0), c(5.0, 2.0, 0.0)]);
        coque.push([c(-5.0, -2.0, 0.0), c(5.0, 2.0, 0.0), c(-5.0, 2.0, 0.0)]);
        let profil = ProfilCoque::depuis_triangles(&coque).expect("profil");
        (
            Arc::new(GrillePont::depuis_triangles(&pont, &coque).expect("grille")),
            profil,
        )
    }

    #[test]
    fn pont_sec_rien_ne_tombe() {
        let (g, profil) = navire();
        let mut e = EauPont::nouvelle(g);
        e.avancer(Vec3::Y, 1.0 / 60.0, |_, _, y| 0.5 - y);
        assert!(lames(&e, Vec3::Y, Some(&profil)).is_empty());
    }

    #[test]
    fn les_filets_tombent_jusqu_a_la_mer_sans_traverser_la_coque() {
        let (g, profil) = navire();
        let mut e = EauPont::nouvelle(g);
        e.h.fill(0.08);
        // Mer à y = 0,5 : 1,5 m sous le pont.
        e.avancer(Vec3::Y, 1.0 / 60.0, |_, _, y| 0.5 - y);
        let filets: Vec<Lame> = lames(&e, Vec3::Y, Some(&profil))
            .into_iter()
            .filter(|l| l.vers_la_mer)
            .collect();
        // Un tous les 2 m, par bord.
        assert_eq!(filets.len(), 10);
        for f in &filets {
            let fin = *f.points.last().expect("points");
            assert!((fin.y - 0.5).abs() < 0.05, "le filet finit à la mer : {fin}");
            for p in &f.points {
                let flanc = profil.demi_largeur(p.x, p.y);
                assert!(p.z.abs() >= flanc, "{p} dans la coque (flanc {flanc})");
            }
            assert!(f.force > 0.5, "{}", f.force);
        }
    }

    #[test]
    fn une_vague_au_dessus_du_pavois_fait_une_lame_vers_le_pont() {
        let (g, _) = navire();
        let mut e = EauPont::nouvelle(g);
        // Mer 30 cm au-dessus du pavois (y = 3).
        e.avancer(Vec3::Y, 1.0 / 60.0, |_, _, y| 3.3 - y);
        let entrantes: Vec<Lame> = lames(&e, Vec3::Y, None)
            .into_iter()
            .filter(|l| !l.vers_la_mer)
            .collect();
        assert_eq!(entrantes.len(), 20);
        for l in &entrantes {
            let (debut, fin) = (l.points[0], *l.points.last().expect("points"));
            // Elle tombe sur l'eau déjà embarquée au bord (quelques cm après une image).
            assert!(debut.y > 3.0 && fin.y < 2.3, "{debut} → {fin}");
            assert!(
                fin.z.abs() < debut.z.abs(),
                "elle tombe vers l'intérieur : {debut} → {fin}"
            );
            assert!(l.force > 0.9, "{}", l.force);
        }
    }

    #[test]
    fn navire_a_la_gite_le_filet_tombe_droit() {
        let (g, _) = navire();
        let mut e = EauPont::nouvelle(g);
        e.h.fill(0.08);
        // 20° de gîte : la verticale penche dans le repère du navire.
        let haut = Quat::from_rotation_x(20f32.to_radians()) * Vec3::Y;
        e.avancer(haut, 1.0 / 60.0, |_, _, y| 0.5 - y);
        for l in lames(&e, haut, None).iter().filter(|l| l.vers_la_mer) {
            let (debut, fin) = (l.points[0], *l.points.last().expect("points"));
            // La chute se fait le long de la verticale réelle.
            let d = fin - debut;
            let horizontale = (d - haut * d.dot(haut)).length();
            assert!(d.dot(haut) < -1.0 && horizontale < 1.0, "{d}");
        }
    }
}

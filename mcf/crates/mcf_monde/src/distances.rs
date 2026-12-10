//! Distances d'affichage du bâti et du décor (E-41), d'après les budgets « mid poly » de
//! `mcf/docs/rendu-lod-objets.md`.
//!
//! - Un objet du décor prend sa catégorie d'après sa **taille réelle** ([`Categorie::du_decor`] : rayon de la sphère
//!   qui englobe le modèle, échelle comprise). Les sections de la bibliothèque ne suffisent pas : « mobilier » a
//!   des kiosques et des bancs, « batiments » a des distributeurs de billets.
//! - Un bâtiment modélisé est de la catégorie [`Categorie::Batiment`] : au-delà de sa fin, son bloc le remplace.
//! - Sans Bevy : le test de budget sans GPU (T1) lit les mêmes distances que le rendu.

/// Catégorie d'affichage d'un modèle posé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Categorie {
    /// Petit objet (bouteille, chaise, cône) : rayon sous [`RAYON_PETIT_M`].
    Petit,
    /// Mobilier urbain (banc, poubelle, borne) : rayon sous [`RAYON_MOBILIER_M`].
    Mobilier,
    /// Grand objet (lampadaire, conteneur, abri) : rayon sous [`RAYON_GRAND_M`].
    Grand,
    /// Structure (pylône, hangar, bâtiment posé en décor) : rayon de [`RAYON_GRAND_M`] ou plus, ou taille inconnue.
    Structure,
    /// Bâtiment modélisé du catalogue (au-delà de sa fin : son bloc).
    Batiment,
}

/// Rayon (m) sous lequel un objet du décor est un [`Categorie::Petit`].
pub const RAYON_PETIT_M: f32 = 0.6;
/// Rayon (m) sous lequel un objet du décor est du [`Categorie::Mobilier`].
pub const RAYON_MOBILIER_M: f32 = 3.0;
/// Rayon (m) sous lequel un objet du décor est un [`Categorie::Grand`].
pub const RAYON_GRAND_M: f32 = 10.0;

/// Distances d'affichage d'une catégorie (m).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Distances {
    /// Début du LOD1 et du LOD2 : le niveau `n` (1 ou 2) est affiché à partir de `seuils_lod[n - 1]`. Les niveaux 3
    /// et 4 (rares) se partagent la fin de la bande du LOD2.
    pub seuils_lod: [f32; 2],
    /// Fin de l'affichage.
    pub fin: f32,
    /// Fondu de sortie, avant [`Distances::fin`].
    pub fondu: f32,
}

impl Categorie {
    /// Toutes les catégories, de la plus petite à la plus grande.
    pub const TOUTES: [Categorie; 5] = [
        Categorie::Petit,
        Categorie::Mobilier,
        Categorie::Grand,
        Categorie::Structure,
        Categorie::Batiment,
    ];

    /// Catégorie d'un objet du décor d'après le rayon (m) de la sphère qui l'englobe, échelle comprise. Un rayon
    /// inconnu ou invalide (`NaN`, négatif) donne [`Categorie::Structure`] : la plus longue distance du décor, donc
    /// aucun objet ne disparaît trop tôt par erreur.
    pub fn du_decor(rayon_m: f32) -> Self {
        if !(rayon_m.is_finite() && rayon_m >= 0.0) {
            Self::Structure
        } else if rayon_m < RAYON_PETIT_M {
            Self::Petit
        } else if rayon_m < RAYON_MOBILIER_M {
            Self::Mobilier
        } else if rayon_m < RAYON_GRAND_M {
            Self::Grand
        } else {
            Self::Structure
        }
    }

    /// Distances de la catégorie (budgets de `rendu-lod-objets.md` ; « Grand » reprend la ligne des véhicules).
    pub const fn distances(self) -> Distances {
        let (seuils_lod, fin, fondu) = match self {
            // Fin du décor à 600 m pour toutes les catégories : les fins du budget (80 / 150 / 300 m) font
            // disparaître de façon visible clôtures, bancs et lampadaires vus de haut à 165 m (mesure E-41 a du
            // 2026-12-10, vue « kavala »). Les seuils de LOD par catégorie servent dès que les modèles ont des LOD (b).
            Self::Petit => ([15.0, 35.0], 600.0, 80.0),
            Self::Mobilier => ([25.0, 60.0], 600.0, 80.0),
            Self::Grand => ([30.0, 80.0], 600.0, 80.0),
            Self::Structure => ([80.0, 200.0], 600.0, 80.0),
            // Au-delà de 1 400 m, le bloc du bâtiment prend le relais (fondu croisé de 200 m).
            Self::Batiment => ([80.0, 200.0], 1400.0, 200.0),
        };
        Distances {
            seuils_lod,
            fin,
            fondu,
        }
    }
}

/// Plus longue distance d'affichage d'un objet du décor (m) : rayon de chargement des modèles du décor.
pub const FIN_DECOR_MAX_M: f32 = Categorie::Structure.distances().fin;

/// Angle d'un pixel (rad) à l'écran de référence : 1 080 lignes, champ vertical de 45° (défaut de Bevy),
/// `2 tan(22,5°) / 1080`. Sert à la fin du décor par taille à l'écran et au passage des LOD automatiques (E-41 b).
pub const ANGLE_PIXEL_REF: f32 = 2.0 * 0.414_213_57 / 1080.0;
/// Diamètre (pixels, écran de référence) sous lequel un objet du décor disparaît (E-41 b).
pub const PIXELS_FIN_DEFAUT: f32 = 8.0;
/// Fin la plus courte d'un objet du décor (m).
pub const FIN_MIN_M: f32 = 50.0;

/// Fin et fondu de sortie (m) d'un objet du décor de rayon `rayon_m` (sphère englobante, échelle comprise) : il
/// disparaît quand son diamètre fait moins de `pixels` pixels à l'écran de référence ([`ANGLE_PIXEL_REF`]), entre
/// [`FIN_MIN_M`] et [`FIN_DECOR_MAX_M`]. Fondu : le plus petit de 80 m et 40 % de la fin. `pixels` nul ou négatif,
/// ou rayon inconnu : [`FIN_DECOR_MAX_M`] (comportement d'avant E-41 b).
pub fn fin_a_l_ecran(rayon_m: f32, pixels: f32) -> (f32, f32) {
    let fin = if rayon_m.is_finite() && rayon_m > 0.0 && pixels.is_finite() && pixels > 0.0 {
        (2.0 * rayon_m / (pixels * ANGLE_PIXEL_REF)).clamp(FIN_MIN_M, FIN_DECOR_MAX_M)
    } else {
        FIN_DECOR_MAX_M
    };
    (fin, (0.4 * fin).min(80.0))
}

/// Bandes de distance `[début, fin[` (m) des niveaux `0..=max` d'une catégorie, sans les fondus : le niveau 0 à
/// partir de 0, le niveau 1 à partir du premier seuil, le niveau 2 à partir du second. Les niveaux 3 et 4 coupent la
/// bande restante en parts égales. Le dernier niveau va jusqu'à la fin.
pub fn bandes(d: &Distances, max: u8) -> Vec<(f32, f32)> {
    let max = usize::from(max);
    let mut debuts = vec![0.0f32];
    debuts.extend(d.seuils_lod.iter().copied().take(max));
    if max > 2 {
        let (a, n) = (d.seuils_lod[1], (max - 1) as f32);
        let pas = (d.fin - a) / n;
        debuts.extend((1..max - 1).map(|k| a + pas * k as f32));
    }
    (0..=max)
        .map(|k| (debuts[k], debuts.get(k + 1).copied().unwrap_or(d.fin)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorie_selon_le_rayon() {
        assert_eq!(Categorie::du_decor(0.3), Categorie::Petit, "cône, bouteille");
        assert_eq!(Categorie::du_decor(0.65), Categorie::Mobilier, "poubelle");
        assert_eq!(Categorie::du_decor(1.2), Categorie::Mobilier, "banc");
        assert_eq!(Categorie::du_decor(4.1), Categorie::Grand, "lampadaire de 8 m");
        assert_eq!(Categorie::du_decor(25.0), Categorie::Structure, "pylône");
        assert_eq!(Categorie::du_decor(f32::NAN), Categorie::Structure);
        assert_eq!(Categorie::du_decor(-1.0), Categorie::Structure);
        assert_eq!(Categorie::du_decor(f32::INFINITY), Categorie::Structure);
    }

    #[test]
    fn distances_croissantes_et_coherentes() {
        let mut fin_avant = 0.0;
        for c in Categorie::TOUTES {
            let d = c.distances();
            assert!(0.0 < d.seuils_lod[0], "{c:?}");
            assert!(d.seuils_lod[0] < d.seuils_lod[1], "{c:?}");
            assert!(d.seuils_lod[1] < d.fin, "{c:?}");
            assert!(0.0 < d.fondu && d.fondu < d.fin - d.seuils_lod[1], "{c:?}");
            assert!(
                d.fin >= fin_avant,
                "{c:?} : une catégorie plus grande ne disparaît pas plus tôt"
            );
            fin_avant = d.fin;
        }
        assert_eq!(FIN_DECOR_MAX_M, 600.0);
    }

    #[test]
    fn fin_selon_la_taille_a_l_ecran() {
        let fin = |r: f32| fin_a_l_ecran(r, PIXELS_FIN_DEFAUT).0;
        // Exemples de la spec : cône ≈ 98 m, banc ≈ 390 m, lampadaire : 600 m.
        assert!((fin(0.3) - 97.8).abs() < 1.0, "{}", fin(0.3));
        assert!((fin(1.2) - 391.1).abs() < 1.0, "{}", fin(1.2));
        assert_eq!(fin(4.1), FIN_DECOR_MAX_M);
        assert_eq!(fin(0.05), FIN_MIN_M, "très petit objet : fin la plus courte");
        assert_eq!(fin_a_l_ecran(0.3, 8.0).1, 0.4 * fin(0.3));
        assert_eq!(fin_a_l_ecran(1.2, 8.0).1, 80.0);
        // Sans taille ou sans seuil : comportement d'avant (600 m).
        assert_eq!(fin_a_l_ecran(f32::NAN, 8.0), (600.0, 80.0));
        assert_eq!(fin_a_l_ecran(0.3, 0.0), (600.0, 80.0));
        // Toujours croissante avec le rayon.
        let mut avant = 0.0;
        for k in 1..200 {
            let f = fin(k as f32 * 0.05);
            assert!(f >= avant);
            avant = f;
        }
    }

    #[test]
    fn bandes_des_niveaux() {
        let d = Categorie::Petit.distances();
        assert_eq!(bandes(&d, 0), vec![(0.0, 600.0)]);
        assert_eq!(bandes(&d, 1), vec![(0.0, 15.0), (15.0, 600.0)]);
        assert_eq!(bandes(&d, 2), vec![(0.0, 15.0), (15.0, 35.0), (35.0, 600.0)]);
        let d = Categorie::Batiment.distances();
        let b = bandes(&d, 4);
        assert_eq!(b.len(), 5);
        assert_eq!(&b[..2], &[(0.0, 80.0), (80.0, 200.0)]);
        assert_eq!(b[2], (200.0, 600.0));
        assert_eq!(b[3], (600.0, 1000.0));
        assert_eq!(b[4], (1000.0, 1400.0));
        for c in Categorie::TOUTES {
            for max in 0..=4 {
                let b = bandes(&c.distances(), max);
                assert_eq!(b.len(), usize::from(max) + 1);
                assert_eq!(b[0].0, 0.0);
                assert_eq!(b.last().map(|x| x.1), Some(c.distances().fin));
                for w in b.windows(2) {
                    assert_eq!(w[0].1, w[1].0, "{c:?} {max} : bandes contiguës");
                    assert!(w[0].0 < w[0].1, "{c:?} {max} : bande vide");
                }
            }
        }
    }
}

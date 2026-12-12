//! Fondations des bâtiments, partie « carte » (spec `mcf/docs/fondations-batiments.md`, étape F2 b) : règle du
//! sol ([`sol_batiment`]), assise des bâtiments avec fondation ([`Assise`]) et **déblai dérivé** côté amont
//! ([`creuser_deblais`]). Le relief source ne change pas : seul le terrain final (`Derive::terrain`) est creusé.
//! `mcf_monde::fondations` réexporte la règle du sol : une seule source pour l'éditeur, le jeu et le serveur.
//!
//! Le sol d'un bâtiment (`y0`) se calcule sur le **relief source**, jamais sur le terrain final : sinon le bâtiment
//! s'enfoncerait dans son propre déblai, et le résultat dépendrait de l'ordre des bâtiments voisins.
//!
//! Menaces (carte non fiable) : empreinte de moins de 3 ou de plus de [`SOMMETS_ASSISE_MAX`] sommets, nombre non
//! fini ou aire nulle : bâtiment sans assise (aucun déblai). Portée du déblai bornée ([`PORTEE_DEBLAI_M`]) : le
//! coût d'un bâtiment est borné par son englobant élargi de 12 m.

use std::collections::{BTreeMap, BTreeSet};

use mcf_geo::{P2, distance_segment, polygone};

use crate::batiments::Batiment;
use crate::ids::Id;
use crate::relief::{BLOC_TERRAIN, Relief};

/// Profondeur du pied des murs (et de la jupe) sous le terrain (m) : aucun jour visible au raccord avec le sol.
pub const ENFOUISSEMENT_M: f64 = 0.3;
/// Le déblai met le terrain à cette distance sous la dalle (m) : pas de clignotement entre sol et dalle.
pub const RETRAIT_DEBLAI_M: f64 = 0.05;
/// Portée du déblai hors de l'empreinte (m), égale à la hauteur maximale de la jupe.
pub const PORTEE_DEBLAI_M: f64 = 12.0;
/// Pente du talus de déblai : 1 m de haut par mètre hors de l'empreinte (45°, la pente par défaut d'un talus).
pub const PENTE_DEBLAI: f64 = 1.0;
/// Sommets maximum de l'empreinte d'un bâtiment avec assise (même borne que la jupe de `mcf_monde`).
pub const SOMMETS_ASSISE_MAX: usize = 2047;

/// Altitude du sol (dalle du rez-de-chaussée) du bâtiment `b` sur le terrain `terrain` (altitude en un point du
/// plan `(x, z)`), décalage vertical compris. Même règle que le rendu et les collisions actuels :
///
/// - bâtiment modélisé : terrain sous le centre de l'empreinte + décalage ;
/// - bloc : idem, relevé au besoin au-dessus du point le plus bas de l'empreinte (murs prolongés jusque-là).
///
/// Pour un bâtiment avec fondation, le terrain à passer est le relief source (voir la doc du module).
pub fn sol_batiment(b: &Batiment, terrain: impl Fn(P2) -> f64) -> f64 {
    let centre = terrain(b.centre());
    if b.modele.is_some() {
        return centre + b.decalage_y_m;
    }
    let bas = b
        .empreinte
        .iter()
        .map(|p| terrain(*p))
        .fold(f64::INFINITY, f64::min)
        - ENFOUISSEMENT_M
        + b.decalage_y_m.min(0.0);
    centre.max(bas + ENFOUISSEMENT_M) + b.decalage_y_m
}

/// Assise d'un bâtiment avec fondation : altitude de sa dalle et empreinte. Le déblai, la jupe, le rendu et les
/// collisions lisent ce `y0`, pas le terrain final.
#[derive(Debug, Clone, PartialEq)]
pub struct Assise {
    /// Altitude de la dalle du rez-de-chaussée (m), calculée sur le relief source.
    pub y0: f64,
    /// Empreinte (copie de celle du bâtiment).
    pub empreinte: Vec<P2>,
}

impl Assise {
    /// Assise du bâtiment `b` sur le relief source `source`. `None` : pas de fondation, ou donnée refusée (voir la
    /// doc du module).
    pub fn de(b: &Batiment, source: &Relief) -> Option<Self> {
        b.fondation?;
        let e = &b.empreinte;
        if !(3..=SOMMETS_ASSISE_MAX).contains(&e.len())
            || e.iter().any(|p| !(p[0].is_finite() && p[1].is_finite()))
            || polygone::aire(e) <= 1e-9
        {
            return None;
        }
        let y0 = sol_batiment(b, |p| source.hauteur(p));
        y0.is_finite().then(|| Self {
            y0,
            empreinte: e.clone(),
        })
    }

    /// Rectangle `(min, max)` (m) que le déblai peut toucher : englobant de l'empreinte élargi de la portée.
    pub fn englobant(&self) -> [P2; 2] {
        let (a, b) = polygone::englobant(&self.empreinte);
        let m = PORTEE_DEBLAI_M + 1.0;
        [[a[0] - m, a[1] - m], [b[0] + m, b[1] + m]]
    }

    /// Altitude maximale du terrain final au point `p` : `y0 − 0,05 + d × pente`, `d` = distance hors de
    /// l'empreinte (0 dedans). `None` au-delà de la portée.
    pub fn borne(&self, p: P2) -> Option<f64> {
        let d = if polygone::contient(&self.empreinte, p) {
            0.0
        } else {
            let n = self.empreinte.len();
            (0..n)
                .map(|k| distance_segment(p, self.empreinte[k], self.empreinte[(k + 1) % n]))
                .fold(f64::INFINITY, f64::min)
        };
        (d <= PORTEE_DEBLAI_M).then_some(self.y0 - RETRAIT_DEBLAI_M + d * PENTE_DEBLAI)
    }
}

/// Assises de tous les bâtiments avec fondation, sur le relief source.
pub fn assises(batiments: &BTreeMap<Id, Batiment>, source: &Relief) -> BTreeMap<Id, Assise> {
    batiments
        .iter()
        .filter_map(|(id, b)| Assise::de(b, source).map(|a| (*id, a)))
        .collect()
}

/// Blocs de terrain ([`BLOC_TERRAIN`]) à refaire quand les assises passent de `avant` à `apres` : ceux de chaque
/// assise ajoutée, retirée ou changée (ancienne et nouvelle position).
pub fn blocs_changes(
    terrain: &Relief,
    avant: &BTreeMap<Id, Assise>,
    apres: &BTreeMap<Id, Assise>,
) -> BTreeSet<(usize, usize)> {
    let mut blocs = BTreeSet::new();
    let ids: BTreeSet<Id> = avant.keys().chain(apres.keys()).copied().collect();
    for id in ids {
        let (a, b) = (avant.get(&id), apres.get(&id));
        if a == b {
            continue;
        }
        for s in [a, b].into_iter().flatten() {
            let [min, max] = s.englobant();
            blocs.extend(terrain.blocs_rectangle(min, max));
        }
    }
    blocs
}

/// Creuse le déblai de chaque assise dans le terrain final `terrain` : `h = min(h, borne)`. Il ne fait que creuser,
/// donc il agit seulement côté amont, et l'ordre des assises ne change rien. `blocs` : seulement les échantillons
/// de ces blocs (`None` : partout).
pub fn creuser_deblais(
    terrain: &mut Relief,
    assises: &BTreeMap<Id, Assise>,
    blocs: Option<&BTreeSet<(usize, usize)>>,
) {
    let (nx, nz, res, o) = (terrain.nx, terrain.nz, terrain.resolution, terrain.origine);
    if nx == 0 || nz == 0 || res.is_nan() || res <= 0.0 {
        return;
    }
    let indice = |v: f64, o: f64, n: usize| (((v - o) / res).floor().max(0.0) as usize).min(n);
    for a in assises.values() {
        let [min, max] = a.englobant();
        let (x0, z0) = (indice(min[0], o[0], nx), indice(min[1], o[1], nz));
        let (x1, z1) = (
            (indice(max[0], o[0], nx) + 1).min(nx),
            (indice(max[1], o[1], nz) + 1).min(nz),
        );
        for iz in z0..z1 {
            for ix in x0..x1 {
                if blocs.is_some_and(|b| !b.contains(&(ix / BLOC_TERRAIN, iz / BLOC_TERRAIN))) {
                    continue;
                }
                let p = [o[0] + ix as f64 * res, o[1] + iz as f64 * res];
                if let Some(borne) = a.borne(p) {
                    let h = &mut terrain.h[iz * nx + ix];
                    *h = h.min(borne as f32);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batiments::{Fondation, ModelePose, Origine};
    use crate::gabarits::Famille;

    fn rectangle(x: f64, z: f64, l: f64, p: f64) -> Vec<P2> {
        vec![[x, z], [x + l, z], [x + l, z + p], [x, z + p]]
    }

    fn batiment(empreinte: Vec<P2>, fondation: bool) -> Batiment {
        Batiment {
            empreinte,
            niveaux: 2,
            hauteur_niveau_m: 3.0,
            famille: Famille::Residentiel,
            origine: Origine::Manuel,
            verrou: false,
            affectation: None,
            modele: Some(ModelePose {
                enseigne: None,
                fiche: "maison".into(),
                cap_deg: 0.0,
                tangage_deg: 0.0,
                roulis_deg: 0.0,
            }),
            decalage_y_m: 0.0,
            fondation: fondation.then_some(Fondation::JUPE),
        }
    }

    /// Relief de 101 × 101 échantillons à 1 m, origine (0, 0), pente de 15 % qui monte vers −X :
    /// h(x) = 100 − 0,15 x.
    fn pente() -> Relief {
        let n = 101;
        Relief {
            nx: n,
            nz: n,
            resolution: 1.0,
            origine: [0.0, 0.0],
            h: (0..n * n)
                .map(|i| (100.0 - 0.15 * (i % n) as f64) as f32)
                .collect(),
        }
    }

    fn assise(empreinte: Vec<P2>) -> Assise {
        Assise::de(&batiment(empreinte, true), &pente()).expect("assise")
    }

    #[test]
    fn sol_comme_le_rendu_actuel() {
        let r = pente();
        let mut m = batiment(rectangle(0.0, 0.0, 20.0, 12.0), false);
        m.decalage_y_m = 0.5;
        // Centre (10, 6) : 100 − 1,5 = 98,5, plus 0,5.
        assert!((sol_batiment(&m, |p| r.hauteur(p)) - 99.0).abs() < 1e-5);
        let mut b = batiment(rectangle(0.0, 0.0, 20.0, 12.0), false);
        b.modele = None;
        assert!((sol_batiment(&b, |p| r.hauteur(p)) - 98.5).abs() < 1e-5);
    }

    #[test]
    fn assise_seulement_avec_fondation() {
        let r = pente();
        assert!(Assise::de(&batiment(rectangle(40.0, 40.0, 20.0, 12.0), false), &r).is_none());
        let a = Assise::de(&batiment(rectangle(40.0, 40.0, 20.0, 12.0), true), &r).expect("assise");
        // Centre (50, 46) : 100 − 7,5.
        assert!((a.y0 - 92.5).abs() < 1e-5, "{}", a.y0);
    }

    #[test]
    fn empreintes_piegees_refusees() {
        let r = pente();
        for e in [
            vec![[0.0, 0.0], [1.0, 0.0]],
            vec![[0.0, 0.0], [f64::NAN, 0.0], [1.0, 1.0]],
            vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]],
            vec![[0.0, 0.0]; SOMMETS_ASSISE_MAX + 1],
        ] {
            assert!(Assise::de(&batiment(e, true), &r).is_none());
        }
    }

    #[test]
    fn borne_dedans_puis_talus_puis_portee() {
        let a = assise(rectangle(40.0, 40.0, 20.0, 12.0));
        let y = a.y0 - RETRAIT_DEBLAI_M;
        assert!((a.borne([45.0, 45.0]).expect("dedans") - y).abs() < 1e-12);
        // 3 m à l'ouest de l'empreinte : 3 m de talus.
        assert!((a.borne([37.0, 45.0]).expect("talus") - (y + 3.0)).abs() < 1e-12);
        assert!(a.borne([40.0 - PORTEE_DEBLAI_M - 0.5, 45.0]).is_none());
    }

    #[test]
    fn deblai_creuse_l_amont_seulement() {
        let source = pente();
        let a = assise(rectangle(40.0, 40.0, 20.0, 12.0));
        let mut t = source.clone();
        let table = BTreeMap::from([(Id::nouveau(), a.clone())]);
        creuser_deblais(&mut t, &table, None);
        let h = |r: &Relief, x: usize, z: usize| f64::from(r.h[z * r.nx + x]);
        // Côté amont (x = 41, terrain 93,85 > y0 = 92,5) : creusé à y0 − 0,05.
        assert!((h(&t, 41, 45) - (a.y0 - RETRAIT_DEBLAI_M)).abs() < 1e-4);
        // Côté aval (x = 59, terrain 91,15 < y0) : intact.
        assert_eq!(h(&t, 59, 45), h(&source, 59, 45));
        // 2 m à l'ouest : borne y0 − 0,05 + 2 = 94,45, au-dessus du terrain (94,3) : intact.
        assert_eq!(h(&t, 38, 45), h(&source, 38, 45));
        // Loin du bâtiment : intact.
        assert_eq!(h(&t, 10, 90), h(&source, 10, 90));
        // Le déblai ne remonte jamais le terrain.
        assert!(t.h.iter().zip(&source.h).all(|(a, b)| a <= b));
    }

    #[test]
    fn deblai_par_blocs_identique_au_complet() {
        let source = pente();
        let table = BTreeMap::from([
            (Id::nouveau(), assise(rectangle(40.0, 40.0, 20.0, 12.0))),
            (Id::nouveau(), assise(rectangle(20.0, 70.0, 8.0, 25.0))),
        ]);
        let mut complet = source.clone();
        creuser_deblais(&mut complet, &table, None);
        let tous: BTreeSet<(usize, usize)> = (0..source.nz.div_ceil(BLOC_TERRAIN))
            .flat_map(|bz| (0..source.nx.div_ceil(BLOC_TERRAIN)).map(move |bx| (bx, bz)))
            .collect();
        let mut partiel = source.clone();
        creuser_deblais(&mut partiel, &table, Some(&tous));
        assert_eq!(partiel.h, complet.h);
        // Un seul bloc : seuls ses échantillons changent.
        let un = BTreeSet::from([(1, 1)]);
        let mut seul = source.clone();
        creuser_deblais(&mut seul, &table, Some(&un));
        for iz in 0..source.nz {
            for ix in 0..source.nx {
                let i = iz * source.nx + ix;
                let attendu = if (ix / BLOC_TERRAIN, iz / BLOC_TERRAIN) == (1, 1) {
                    complet.h[i]
                } else {
                    source.h[i]
                };
                assert_eq!(seul.h[i], attendu, "({ix}, {iz})");
            }
        }
    }

    #[test]
    fn blocs_changes_ancienne_et_nouvelle_position() {
        let source = pente();
        let id = Id::nouveau();
        let avant = BTreeMap::from([(id, assise(rectangle(10.0, 10.0, 6.0, 6.0)))]);
        assert!(blocs_changes(&source, &avant, &avant).is_empty());
        let apres = BTreeMap::from([(id, assise(rectangle(80.0, 80.0, 6.0, 6.0)))]);
        let b = blocs_changes(&source, &avant, &apres);
        assert!(b.contains(&(0, 0)) && b.contains(&(2, 2)), "{b:?}");
        assert_eq!(blocs_changes(&source, &avant, &BTreeMap::new()), {
            let [min, max] = avant[&id].englobant();
            source.blocs_rectangle(min, max).into_iter().collect()
        });
    }
}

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
//!
//! Étape F4 b : **couloirs des rampes côté amont** ([`CouloirRampe`]). Les portes de garage viennent du `.glb` du
//! modèle, lu par `mcf_monde` : l'appelant (éditeur, jeu, serveur) calcule les couloirs avec
//! `mcf_monde::fondations::couloirs_rampes` sur le relief source et les donne à la carte
//! (`Carte::fixer_couloirs`). Ils sont dérivés, jamais écrits dans le fichier de carte. [`couloirs_retenus`] les
//! filtre (bornes, nombres finis, bâtiment avec fondation et rampes) ; [`creuser_deblais`] les creuse.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::SQRT_2;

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
/// Longueur maximale d'un couloir de rampe (m) : celle d'une rampe (`mcf_monde::fondations::LONGUEUR_RAMPE_MAX_M`).
pub const LONGUEUR_COULOIR_MAX_M: f64 = 10.0;
/// Demi-largeur maximale d'un couloir de rampe (m).
pub const DEMI_LARGEUR_COULOIR_MAX_M: f64 = 4.0;
/// Pente maximale d'un couloir de rampe (15 %, `mcf_monde::fondations::PENTE_RAMPE_MAX`).
pub const PENTE_COULOIR_MAX: f64 = 0.15;
/// Couloirs gardés au plus par bâtiment (autant que de portes traitées par `mcf_monde`).
pub const COULOIRS_MAX: usize = 8;
/// Écart maximal entre le seuil d'un couloir et la dalle (m) : porte au rez-de-chaussée.
const ECART_SEUIL_COULOIR_MAX_M: f64 = 1.5;
/// Distance maximale entre le départ d'un couloir et l'empreinte (m) : porte en façade.
const DISTANCE_DEPART_COULOIR_MAX_M: f64 = 2.0;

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

/// Couloir d'une rampe de garage côté amont (F4 b) : le terrain final y est creusé jusque sous le sol de la rampe.
/// Donnée dérivée, calculée sur le relief source par `mcf_monde::fondations::couloirs_rampes`.
///
/// Repère : `l` = distance le long de `n` depuis `depart` (0 à la façade), `s` = distance le long de l'arête. Sol
/// de la rampe : `seuil + pente × l` (il monte vers l'extérieur, jusqu'au terrain).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CouloirRampe {
    /// Départ, sur l'arête de la façade (m).
    pub depart: P2,
    /// Normale extérieure unitaire de la façade.
    pub n: P2,
    /// Demi-largeur de la rampe (m).
    pub demi_largeur: f64,
    /// Longueur horizontale de la rampe, de la façade au pied (m).
    pub longueur: f64,
    /// Altitude du seuil de la porte (m).
    pub seuil: f64,
    /// Pente du sol de la rampe (12 % ou 15 %).
    pub pente: f64,
    /// Rampe coupée à [`LONGUEUR_COULOIR_MAX_M`] : son pied n'atteint pas le terrain (avertissement de l'éditeur).
    pub coupee: bool,
}

/// Marge creusée autour d'un couloir (m) pour un terrain de pas `resolution` : la diagonale d'une maille. Ainsi,
/// les quatre coins de toute maille qui touche le couloir sont creusés, et aucun triangle du terrain ne passe
/// au-dessus du sol de la rampe (le terrain est interpolé entre les échantillons).
pub fn marge_couloir(resolution: f64) -> f64 {
    resolution * SQRT_2
}

impl CouloirRampe {
    /// Valeurs finies et dans les bornes ([`LONGUEUR_COULOIR_MAX_M`], [`DEMI_LARGEUR_COULOIR_MAX_M`],
    /// [`PENTE_COULOIR_MAX`]), normale unitaire.
    pub fn valide(&self) -> bool {
        let v = [
            self.depart[0],
            self.depart[1],
            self.n[0],
            self.n[1],
            self.demi_largeur,
            self.longueur,
            self.seuil,
            self.pente,
        ];
        v.iter().all(|x| x.is_finite())
            && self.demi_largeur > 0.0
            && self.demi_largeur <= DEMI_LARGEUR_COULOIR_MAX_M
            && self.longueur > 0.0
            && self.longueur <= LONGUEUR_COULOIR_MAX_M
            && self.pente > 0.0
            && self.pente <= PENTE_COULOIR_MAX
            && (self.n[0] * self.n[0] + self.n[1] * self.n[1] - 1.0).abs() < 1e-6
    }

    /// Altitude du sol de la rampe à la distance `l` de la façade (m).
    pub fn sol(&self, l: f64) -> f64 {
        self.seuil + self.pente * l
    }

    /// Altitude maximale du terrain final au point `p`, avec la marge `marge` ([`marge_couloir`]) :
    ///
    /// - dans le couloir élargi de la marge (`l` de `−marge` à `longueur + marge`) : `sol(l) − 0,05`, le sol
    ///   prolongé en ligne droite (il ne fait que creuser : `min` avec le terrain) ;
    /// - au-delà : talus de 45° comme le déblai, depuis le bord du couloir élargi ;
    /// - `None` au-delà de [`PORTEE_DEBLAI_M`] de ce bord.
    pub fn borne(&self, p: P2, marge: f64) -> Option<f64> {
        let d = [p[0] - self.depart[0], p[1] - self.depart[1]];
        let l = d[0] * self.n[0] + d[1] * self.n[1];
        let s = d[1] * self.n[0] - d[0] * self.n[1];
        let lc = l.clamp(-marge, self.longueur + marge);
        let el = (l - lc).abs();
        let es = (s.abs() - self.demi_largeur - marge).max(0.0);
        let e = (el * el + es * es).sqrt();
        (e <= PORTEE_DEBLAI_M).then_some(self.sol(lc) - RETRAIT_DEBLAI_M + e * PENTE_DEBLAI)
    }

    /// Rectangle `(min, max)` (m) que le creusement peut toucher : couloir élargi de la marge, puis de la portée.
    pub fn englobant(&self, marge: f64) -> [P2; 2] {
        let t = [-self.n[1], self.n[0]];
        let (l0, l1) = (-marge, self.longueur + marge);
        let s = self.demi_largeur + marge;
        let coins = [(l0, -s), (l0, s), (l1, -s), (l1, s)].map(|(l, s)| {
            [
                self.depart[0] + self.n[0] * l + t[0] * s,
                self.depart[1] + self.n[1] * l + t[1] * s,
            ]
        });
        let m = PORTEE_DEBLAI_M + 1.0;
        let (mut a, mut b) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for c in coins {
            a = [a[0].min(c[0]), a[1].min(c[1])];
            b = [b[0].max(c[0]), b[1].max(c[1])];
        }
        [[a[0] - m, a[1] - m], [b[0] + m, b[1] + m]]
    }
}

/// Couloirs effectivement creusés : ceux de `couloirs` (donnés par l'appelant) dont le bâtiment existe, a une
/// fondation avec rampes et une assise ; chaque couloir valide ([`CouloirRampe::valide`]), au rez-de-chaussée
/// (seuil à moins de 1,5 m de la dalle) et en façade (départ à moins de 2 m de l'empreinte) ; au plus
/// [`COULOIRS_MAX`] par bâtiment, dans l'ordre donné. Un couloir resté d'une ancienne pose est ainsi écarté.
pub fn couloirs_retenus(
    couloirs: &BTreeMap<Id, Vec<CouloirRampe>>,
    batiments: &BTreeMap<Id, Batiment>,
    assises: &BTreeMap<Id, Assise>,
) -> BTreeMap<Id, Vec<CouloirRampe>> {
    let mut r = BTreeMap::new();
    for (id, liste) in couloirs {
        let (Some(b), Some(a)) = (batiments.get(id), assises.get(id)) else {
            continue;
        };
        if !b.fondation.is_some_and(|f| f.rampes) {
            continue;
        }
        let n = a.empreinte.len();
        let gardes: Vec<CouloirRampe> = liste
            .iter()
            .filter(|c| {
                c.valide()
                    && (c.seuil - a.y0).abs() < ECART_SEUIL_COULOIR_MAX_M
                    && (0..n)
                        .map(|k| distance_segment(c.depart, a.empreinte[k], a.empreinte[(k + 1) % n]))
                        .fold(f64::INFINITY, f64::min)
                        <= DISTANCE_DEPART_COULOIR_MAX_M
            })
            .take(COULOIRS_MAX)
            .copied()
            .collect();
        if !gardes.is_empty() {
            r.insert(*id, gardes);
        }
    }
    r
}

/// Blocs de terrain à refaire quand les couloirs retenus passent de `avant` à `apres` : ceux de chaque bâtiment
/// dont la liste a changé (ancienne et nouvelle liste).
pub fn blocs_couloirs_changes(
    terrain: &Relief,
    avant: &BTreeMap<Id, Vec<CouloirRampe>>,
    apres: &BTreeMap<Id, Vec<CouloirRampe>>,
) -> BTreeSet<(usize, usize)> {
    let marge = marge_couloir(terrain.resolution);
    let mut blocs = BTreeSet::new();
    let ids: BTreeSet<Id> = avant.keys().chain(apres.keys()).copied().collect();
    for id in ids {
        let (a, b) = (avant.get(&id), apres.get(&id));
        if a == b {
            continue;
        }
        for c in [a, b].into_iter().flatten().flatten() {
            let [min, max] = c.englobant(marge);
            blocs.extend(terrain.blocs_rectangle(min, max));
        }
    }
    blocs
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

/// Creuse le déblai de chaque assise, puis chaque couloir de rampe ([`CouloirRampe::borne`]), dans le terrain final
/// `terrain` : `h = min(h, borne)`. Il ne fait que creuser, donc il agit seulement côté amont, et l'ordre des
/// assises et des couloirs ne change rien. `blocs` : seulement les échantillons de ces blocs (`None` : partout).
pub fn creuser_deblais(
    terrain: &mut Relief,
    assises: &BTreeMap<Id, Assise>,
    couloirs: &BTreeMap<Id, Vec<CouloirRampe>>,
    blocs: Option<&BTreeSet<(usize, usize)>>,
) {
    let res = terrain.resolution;
    if terrain.nx == 0 || terrain.nz == 0 || !res.is_finite() || res <= 0.0 {
        return;
    }
    for a in assises.values() {
        creuser(terrain, a.englobant(), |p| a.borne(p), blocs);
    }
    let marge = marge_couloir(res);
    for c in couloirs.values().flatten() {
        creuser(terrain, c.englobant(marge), |p| c.borne(p, marge), blocs);
    }
}

/// `h = min(h, borne(p))` sur les échantillons du rectangle `[min, max]` (et des blocs `blocs`).
fn creuser(
    terrain: &mut Relief,
    [min, max]: [P2; 2],
    borne: impl Fn(P2) -> Option<f64>,
    blocs: Option<&BTreeSet<(usize, usize)>>,
) {
    let (nx, nz, res, o) = (terrain.nx, terrain.nz, terrain.resolution, terrain.origine);
    let indice = |v: f64, o: f64, n: usize| (((v - o) / res).floor().max(0.0) as usize).min(n);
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
            if let Some(borne) = borne(p) {
                let h = &mut terrain.h[iz * nx + ix];
                *h = h.min(borne as f32);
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
        creuser_deblais(&mut t, &table, &BTreeMap::new(), None);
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
        creuser_deblais(&mut complet, &table, &BTreeMap::new(), None);
        let tous: BTreeSet<(usize, usize)> = (0..source.nz.div_ceil(BLOC_TERRAIN))
            .flat_map(|bz| (0..source.nx.div_ceil(BLOC_TERRAIN)).map(move |bx| (bx, bz)))
            .collect();
        let mut partiel = source.clone();
        creuser_deblais(&mut partiel, &table, &BTreeMap::new(), Some(&tous));
        assert_eq!(partiel.h, complet.h);
        // Un seul bloc : seuls ses échantillons changent.
        let un = BTreeSet::from([(1, 1)]);
        let mut seul = source.clone();
        creuser_deblais(&mut seul, &table, &BTreeMap::new(), Some(&un));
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

    /// Relief de `n` × `n` échantillons au pas `res`, origine (0, 0), pente `p` qui monte vers −X : h = 100 − p x.
    fn pente_x(n: usize, res: f64, p: f64) -> Relief {
        Relief {
            nx: n,
            nz: n,
            resolution: res,
            origine: [0.0, 0.0],
            h: (0..n * n)
                .map(|i| (100.0 - p * (i % n) as f64 * res) as f32)
                .collect(),
        }
    }

    /// Couloir d'une façade ouest (x = `x`), porte centrée en `z`, rampe vers −X (côté amont de `pente_x`).
    fn couloir(x: f64, z: f64, seuil: f64, longueur: f64) -> CouloirRampe {
        CouloirRampe {
            depart: [x, z],
            n: [-1.0, 0.0],
            demi_largeur: 1.5,
            longueur,
            seuil,
            pente: 0.12,
            coupee: false,
        }
    }

    #[test]
    fn couloir_borne_sol_marge_talus_portee() {
        let c = couloir(50.0, 50.0, 97.0, 7.0);
        let r = RETRAIT_DEBLAI_M;
        let b = |p: P2| c.borne(p, 1.0);
        // Dans le couloir, 3 m devant la façade : sol de la rampe moins 5 cm.
        assert!((b([47.0, 50.5]).expect("couloir") - (97.36 - r)).abs() < 1e-12);
        // Dans la marge : même sol.
        assert!((b([47.0, 52.4]).expect("marge") - (97.36 - r)).abs() < 1e-12);
        // 2 m au-delà de la marge : talus de 45°.
        assert!((b([47.0, 54.5]).expect("talus") - (97.36 - r + 2.0)).abs() < 1e-12);
        // Derrière la façade (dans le bâtiment) : sol prolongé en ligne droite, jusqu'à la marge.
        assert!((b([50.5, 50.0]).expect("derrière") - (97.0 - 0.06 - r)).abs() < 1e-12);
        // Au-delà du pied (marge comprise) : talus.
        assert!((b([41.0, 50.0]).expect("pied") - (c.sol(8.0) - r + 1.0)).abs() < 1e-12);
        // Hors de portée.
        assert!(b([47.0, 50.0 + 2.5 + PORTEE_DEBLAI_M + 0.1]).is_none());
        // L'englobant contient tout ce qui a une borne.
        let [min, max] = c.englobant(1.0);
        for p in [
            [47.0, 50.0 + 2.5 + PORTEE_DEBLAI_M],
            [50.0 + 1.0 + PORTEE_DEBLAI_M, 50.0],
        ] {
            assert!(b(p).is_some() && (min[0]..=max[0]).contains(&p[0]) && (min[1]..=max[1]).contains(&p[1]));
        }
    }

    /// Couloir oblique sur une pente montante, terrain au pas de 4 m (carte de 32 km) : le terrain final, interpolé
    /// entre les échantillons, reste sous le sol de la rampe partout dans le couloir ; rien ne remonte.
    #[test]
    fn couloir_creuse_le_terrain_sous_la_rampe() {
        for res in [1.0, 2.0, 4.0] {
            let n = (160.0 / res) as usize + 1;
            let source = pente_x(n, res, 0.05);
            let (k, sn) = (0.8, 0.6);
            let c = CouloirRampe {
                depart: [81.3, 77.9],
                n: [-k, sn],
                demi_largeur: 1.75,
                longueur: 8.5,
                seuil: 95.6,
                pente: 0.12,
                coupee: false,
            };
            assert!(c.valide());
            let mut t = source.clone();
            let table = BTreeMap::from([(Id::nouveau(), vec![c])]);
            creuser_deblais(&mut t, &BTreeMap::new(), &table, None);
            assert!(
                t.h.iter().zip(&source.h).all(|(a, b)| a <= b),
                "le creusement ne remonte rien"
            );
            let tt = [-c.n[1], c.n[0]];
            let mut vus = 0;
            for i in 0..=34 {
                for j in 0..=14 {
                    let l = c.longueur * i as f64 / 34.0;
                    let s = c.demi_largeur * (j as f64 / 7.0 - 1.0);
                    let p = [
                        c.depart[0] + c.n[0] * l + tt[0] * s,
                        c.depart[1] + c.n[1] * l + tt[1] * s,
                    ];
                    let sol = c.sol(l) - RETRAIT_DEBLAI_M;
                    for h in [t.hauteur(p), t.hauteur_maillage(p)] {
                        assert!(
                            h <= sol + 1e-4,
                            "pas {res} m, l = {l}, s = {s} : terrain {h} > sol {sol}"
                        );
                    }
                    vus += 1;
                }
            }
            assert_eq!(vus, 35 * 15);
        }
    }

    #[test]
    fn couloirs_par_blocs_identiques_au_complet_et_ordre_indifferent() {
        let source = pente_x(101, 1.0, 0.05);
        let (a, b) = (Id::nouveau(), Id::nouveau());
        let avant = BTreeMap::from([
            (
                a,
                vec![couloir(40.0, 20.0, 97.5, 7.0), couloir(40.0, 30.0, 97.5, 7.0)],
            ),
            (b, vec![couloir(70.0, 80.0, 96.0, 5.0)]),
        ]);
        let mut apres = avant.clone();
        apres.insert(b, vec![couloir(75.0, 60.0, 95.8, 6.0)]);
        let complet = |couloirs: &BTreeMap<Id, Vec<CouloirRampe>>| {
            let mut t = source.clone();
            creuser_deblais(&mut t, &BTreeMap::new(), couloirs, None);
            t
        };
        // Terrain d'avant, puis seulement les blocs changés refaits depuis la source.
        let mut t = complet(&avant);
        let blocs = blocs_couloirs_changes(&source, &avant, &apres);
        assert!(!blocs.is_empty());
        assert!(blocs_couloirs_changes(&source, &avant, &avant).is_empty());
        for iz in 0..t.nz {
            for ix in 0..t.nx {
                if blocs.contains(&(ix / BLOC_TERRAIN, iz / BLOC_TERRAIN)) {
                    t.h[iz * t.nx + ix] = source.h[iz * t.nx + ix];
                }
            }
        }
        creuser_deblais(&mut t, &BTreeMap::new(), &apres, Some(&blocs));
        assert_eq!(t.h, complet(&apres).h);
        // Ordre des couloirs d'un bâtiment indifférent.
        let mut inverse = apres.clone();
        inverse.get_mut(&a).expect("a").reverse();
        assert_eq!(complet(&inverse).h, complet(&apres).h);
    }

    #[test]
    fn couloirs_retenus_bornes_et_fondation() {
        let source = pente_x(101, 1.0, 0.05);
        let e = rectangle(40.0, 40.0, 20.0, 12.0);
        let (avec, sans_rampes, sans_assise, absent) =
            (Id::nouveau(), Id::nouveau(), Id::nouveau(), Id::nouveau());
        let mut b_sans = batiment(e.clone(), true);
        b_sans.fondation = Some(Fondation {
            rampes: false,
            ..Fondation::JUPE
        });
        let batiments = BTreeMap::from([
            (avec, batiment(e.clone(), true)),
            (sans_rampes, b_sans),
            (sans_assise, batiment(e.clone(), false)),
        ]);
        let tables = assises(&batiments, &source);
        let y0 = tables[&avec].y0;
        let bon = couloir(40.0, 46.0, y0, 6.0);
        let mut fous = Vec::new();
        let retouches: [fn(&mut CouloirRampe); 9] = [
            |c: &mut CouloirRampe| c.longueur = LONGUEUR_COULOIR_MAX_M + 0.1,
            |c: &mut CouloirRampe| c.demi_largeur = DEMI_LARGEUR_COULOIR_MAX_M + 0.1,
            |c: &mut CouloirRampe| c.pente = 0.2,
            |c: &mut CouloirRampe| c.seuil = f64::NAN,
            |c: &mut CouloirRampe| c.depart[0] = f64::INFINITY,
            |c: &mut CouloirRampe| c.n = [-2.0, 0.0],
            |c: &mut CouloirRampe| c.longueur = 0.0,
            // Seuil loin de la dalle, départ loin de la façade : couloir d'une ancienne pose.
            |c: &mut CouloirRampe| c.seuil += 2.0,
            |c: &mut CouloirRampe| c.depart[0] -= 5.0,
        ];
        for f in retouches {
            let mut c = bon;
            f(&mut c);
            fous.push(c);
        }
        let mut liste = fous.clone();
        liste.extend(std::iter::repeat_n(bon, COULOIRS_MAX + 1));
        let donnes = BTreeMap::from([
            (avec, liste),
            (sans_rampes, vec![bon]),
            (sans_assise, vec![bon]),
            (absent, vec![bon]),
        ]);
        let r = couloirs_retenus(&donnes, &batiments, &tables);
        assert_eq!(r.keys().copied().collect::<Vec<_>>(), vec![avec]);
        assert_eq!(r[&avec], vec![bon; COULOIRS_MAX]);
        // Aucun couloir retenu : aucune entrée.
        let r = couloirs_retenus(&BTreeMap::from([(avec, fous)]), &batiments, &tables);
        assert!(r.is_empty());
    }
}

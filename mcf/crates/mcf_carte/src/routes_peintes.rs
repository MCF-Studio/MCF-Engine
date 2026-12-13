//! Dessin vectoriel dérivé des routes : aplats et lignes, sans altitude, terrassement ni objet de rendu.
//! Les triangles sont des données de couverture du matériau du terrain, jamais des maillages superposés.

use std::collections::{BTreeMap, BTreeSet};

use crate::{geometrie::GeoReseau, ids::Id, peinture::Surface, reseau::Reseau};
use mcf_geo::{ClasseRoute, P2, ProfilRoute, Revetement, TableProfils};

/// Code de la peinture blanche des marquages (les revêtements gardent les codes de `peinture`).
pub const BLANC: u8 = 9;
/// Largeur des lignes (m). Indépendante de la grille de peinture manuelle.
pub const LARGEUR_LIGNE_M: f64 = 0.12;

/// Revêtement des trottoirs peints (E-16, retour d'Aroun 2026-12-05 : rues sans trottoir). La bordure
/// surélevée en 3D viendra ensuite ; ici, seulement la couverture du sol.
pub const TROTTOIR: Surface = Surface::Dalles;
/// Priorité des trottoirs : sous toute chaussée (tronçons dès 10, carrefours 40), au-dessus du terrain.
const PRIORITE_TROTTOIR: u32 = 5;
/// Couleur des trottoirs sur le plan stylisé (sRGB).
const COULEUR_TROTTOIR: [u8; 3] = [196, 192, 184];

/// Le profil a des trottoirs revêtus (ruelle, rue, avenue par défaut). Règle partagée avec le graphe des piétons de
/// `mcf_monde` (B-07) : un piéton marche là où le trottoir est dessiné.
pub fn a_trottoir(profil: &ProfilRoute) -> bool {
    profil.cote == mcf_geo::Cote::Trottoir && profil.revetement == Revetement::Revetu && profil.cote_m > 0.0
}

/// Un triangle de dessin dans le plan horizontal.
#[derive(Debug, Clone)]
pub struct TriangleRoute {
    /// Sommets dans le sens positif du plan XZ.
    pub points: [P2; 3],
    /// Code du matériau ; 0 laisse voir le terrain (îlot, terre-plein).
    pub surface: u8,
    /// Priorité : fond routier, carrefour, îlot, puis marquages.
    pub priorite: u32,
    /// Arêtes qui sont de véritables contours : bits 0 (AB), 1 (BC), 2 (CA).
    /// Les arêtes de triangulation internes ne doivent pas créer de joint au rendu.
    pub contours: u8,
    /// Couleur du plan stylisé, en sRGB.
    pub couleur_plan: [u8; 3],
}

impl TriangleRoute {
    /// Rectangle englobant.
    pub fn bornes(&self) -> [P2; 2] {
        let mut a = [f64::INFINITY; 2];
        let mut b = [f64::NEG_INFINITY; 2];
        for p in self.points {
            for k in 0..2 {
                a[k] = a[k].min(p[k]);
                b[k] = b[k].max(p[k]);
            }
        }
        [a, b]
    }

    /// Couverture pleine (utilisée aussi par les contrôles hors rendu).
    pub fn contient(&self, p: P2) -> bool {
        (0..3).all(|i| croix(self.points[i], self.points[(i + 1) % 3], p) >= -1e-8)
    }

    /// Intersection avec une case de l'index. Le rectangle englobant seul remplit inutilement toute la
    /// diagonale d'une grande carte lorsqu'un triangle de chaussée suit un long segment oblique.
    pub fn touche_rectangle(&self, a: P2, b: P2) -> bool {
        let [min, max] = self.bornes();
        if (0..2).any(|k| max[k] < a[k] || min[k] > b[k]) {
            return false;
        }
        let coins = [a, [b[0], a[1]], b, [a[0], b[1]]];
        !(0..3).any(|k| {
            coins
                .iter()
                .all(|p| croix(self.points[k], self.points[(k + 1) % 3], *p) < -1e-8)
        })
    }
}

fn croix(a: P2, b: P2, p: P2) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// Dessin d'une version du réseau, recalculable depuis les données de carte.
#[derive(Debug, Default)]
pub struct DessinRoutes {
    /// Triangles de couverture et de marquage.
    pub triangles: Vec<TriangleRoute>,
}

impl DessinRoutes {
    fn triangle(
        &mut self,
        mut p: [P2; 3],
        surface: u8,
        priorite: u32,
        mut contours: u8,
        couleur_plan: [u8; 3],
    ) {
        let aire = croix(p[0], p[1], p[2]);
        if aire.abs() < 1e-10 {
            return;
        }
        if aire < 0.0 {
            p.swap(1, 2);
            contours = ((contours & 1) << 2) | (contours & 2) | ((contours & 4) >> 2);
        }
        self.triangles.push(TriangleRoute {
            points: p,
            surface,
            priorite,
            contours,
            couleur_plan,
        });
    }

    fn bande(&mut self, [gauche, droite]: [&[P2]; 2], surface: u8, priorite: u32, couleur: [u8; 3]) {
        let n = gauche.len().saturating_sub(1);
        for i in 0..n {
            let [a, b, c, d] = [gauche[i], droite[i], droite[i + 1], gauche[i + 1]];
            self.triangle([a, b, c], surface, priorite, 2 | u8::from(i == 0), couleur);
            self.triangle(
                [a, c, d],
                surface,
                priorite,
                4 | (u8::from(i + 1 == n) << 1),
                couleur,
            );
        }
    }

    fn polygone(&mut self, poly: &[P2], surface: u8, priorite: u32, couleur: [u8; 3]) {
        let n = poly.len();
        for t in mcf_geo::polygone::trianguler(poly) {
            let mut contours = 0;
            for k in 0..3 {
                let a = t[k];
                let b = t[(k + 1) % 3];
                if (a + 1) % n == b || (b + 1) % n == a {
                    contours |= 1 << k;
                }
            }
            self.triangle(t.map(|i| poly[i]), surface, priorite, contours, couleur);
        }
    }

    fn tracer_ligne(&mut self, axe: &[P2], decalage: f64) {
        let axe = mcf_geo::decaler(axe, decalage);
        let profil = ProfilRoute {
            chaussee_m: LARGEUR_LIGNE_M,
            cote_m: 0.0,
            cote: mcf_geo::Cote::Aucun,
            revetement: Revetement::Revetu,
            pente_max: 1.0,
            couleur_plan: [235; 3],
            terre_plein_m: 0.0,
        };
        // Profil technique de dessin de ligne, pas un profil de route validé (largeur < 0,5 m).
        if let Some(b) = mcf_geo::bandes(&axe, &profil).first() {
            self.bande([&b.gauche, &b.droite], BLANC, 100, [235; 3]);
        }
    }

    /// Lignes de rive, de terre-plein et d'axe, sur des chaînes de tronçons.
    ///
    /// Un simple coude ([`crate::geometrie::GeoNoeud::coude`] : deux bras de même classe et de même revêtement,
    /// à 120° ou plus, souvent laissé par l'import OSM) ne coupe pas les lignes (E-38, carte du jeu : 19 coudes de
    /// 143° à 176° sur la route du nord-ouest de Kavala, parfois à 5 m l'un de l'autre). Les lignes suivent
    /// l'axe complet à travers le coude, en onglet, comme la chaussée (E-38 bis : même règle, sinon la ligne
    /// sortait de la chaussée rétrécie par le raccord). Elles restent rognées aux vrais carrefours (trois bras et
    /// plus), aux impasses, aux ronds-points et quand la classe, le revêtement ou les marquages changent. Une
    /// chaîne d'un seul tronçon donne exactement les lignes d'avant (axe rogné, phase des tirets sur l'abscisse de
    /// l'axe complet).
    fn marquages(
        &mut self,
        reseau: &Reseau,
        geo: &GeoReseau,
        profils: &TableProfils,
        marques: &BTreeMap<Id, (ClasseRoute, Surface)>,
    ) {
        let mut bras = BTreeMap::<Id, Vec<Id>>::new();
        for id in geo.troncons.keys() {
            if let Some(t) = reseau.troncons.get(id) {
                bras.entry(t.de).or_default().push(*id);
                bras.entry(t.vers).or_default().push(*id);
            }
        }
        // Tronçon qui prolonge `id` au nœud `n` sans couper les lignes : seulement à un coude de la géométrie, là où
        // la chaussée continue elle aussi en onglet.
        let suite = |n: Id, id: Id| -> Option<Id> {
            if !geo.noeuds.get(&n).is_some_and(|g| g.coude) {
                return None;
            }
            let l = bras.get(&n)?;
            let autre = if l[0] == id { l[1] } else { l[0] };
            (autre != id && marques.get(&autre) == marques.get(&id)).then_some(autre)
        };
        // Sens de parcours : `true` = de `de` vers `vers`.
        let entree = |id: Id, avant: bool| {
            let t = &reseau.troncons[&id];
            if avant { t.de } else { t.vers }
        };
        let sortie = |id: Id, avant: bool| entree(id, !avant);
        let mut vus = BTreeSet::<Id>::new();
        for (&depart, &(classe, _)) in marques {
            if vus.contains(&depart) {
                continue;
            }
            // Remonter au début de la chaîne. Une boucle fermée commence à `depart`, sans recul.
            let mut debut = (depart, true);
            let mut boucle = false;
            for _ in 0..marques.len() {
                let n = entree(debut.0, debut.1);
                let Some(p) = suite(n, debut.0) else {
                    break;
                };
                if p == depart {
                    boucle = true;
                    debut = (depart, true);
                    break;
                }
                debut = (p, reseau.troncons[&p].vers == n);
            }
            // Parcourir la chaîne et mettre bout à bout les axes complets.
            let (mut id, mut avant) = debut;
            let mut axe = Vec::<P2>::new();
            let (mut recul_debut, mut recul_fin) = (0.0, 0.0);
            for k in 0..marques.len() {
                vus.insert(id);
                let g = &geo.troncons[&id];
                let (r_entree, r_sortie) = if avant {
                    (g.recul_debut, g.recul_fin)
                } else {
                    (g.recul_fin, g.recul_debut)
                };
                if k == 0 {
                    recul_debut = r_entree;
                }
                recul_fin = r_sortie;
                let morceau: Vec<P2> = if avant {
                    g.axe.clone()
                } else {
                    g.axe.iter().rev().copied().collect()
                };
                let deja = axe
                    .last()
                    .zip(morceau.first())
                    .is_some_and(|(a, b)| mcf_geo::distance(*a, *b) < 1e-6);
                axe.extend(morceau.into_iter().skip(usize::from(deja)));
                let n = sortie(id, avant);
                match suite(n, id) {
                    Some(p) if !vus.contains(&p) => {
                        avant = reseau.troncons[&p].de == n;
                        id = p;
                    }
                    _ => break,
                }
            }
            if boucle {
                (recul_debut, recul_fin) = (0.0, 0.0);
            }
            let axe = mcf_geo::rogner(&axe, recul_debut, recul_fin);
            self.lignes(&axe, recul_debut, profils.get(classe));
        }
    }

    /// Lignes d'un axe déjà rogné ; `recul_debut` place la phase des tirets sur l'abscisse de l'axe complet.
    fn lignes(&mut self, axe: &[P2], recul_debut: f64, profil: &ProfilRoute) {
        if axe.len() < 2 {
            return;
        }
        let demi = profil.chaussee_m * 0.5;
        for offset in [-demi + 0.20, demi - 0.20] {
            self.tracer_ligne(axe, offset);
        }
        let terre_plein = profil.terre_plein_m * 0.5;
        if terre_plein > 0.0 {
            for o in [-terre_plein - 0.2, terre_plein + 0.2] {
                self.tracer_ligne(axe, o);
            }
        }
        let offsets: Vec<f64> = if profil.chaussee_m >= 11.0 {
            vec![-(demi + terre_plein) * 0.5, (demi + terre_plein) * 0.5]
        } else if terre_plein == 0.0 && profil.chaussee_m >= 5.0 {
            vec![0.0]
        } else {
            Vec::new()
        };
        let longueur = mcf_geo::longueur(axe);
        // Traits de 3 m, cycle de 12 m ; la phase suit l'abscisse de l'axe complet.
        let mut s = -(recul_debut % 12.0);
        while s < longueur {
            let a = s.max(0.0);
            let b = (s + 3.0).min(longueur);
            if b > a {
                let tiret = mcf_geo::rogner(axe, a, longueur - b);
                for &o in &offsets {
                    self.tracer_ligne(&tiret, o);
                }
            }
            s += 12.0;
        }
    }

    /// Deux contours opposés au même endroit ne sont pas des bords extérieurs.
    /// Sinon le shader prend max(½, ½) au joint et laisse transparaître le terrain.
    /// Seuls les bouts des bandes et les triangles des carrefours sont candidats.
    fn souder(&mut self, candidats: impl Iterator<Item = usize>) {
        // Au micromètre pour absorber les écarts de calcul des onglets en sens inverse.
        let point = |p: P2| p.map(|x| (x * 1_000_000.0).round() as i64);
        let mut bords = std::collections::HashMap::<_, (usize, u8)>::new();
        for i in candidats {
            let t = &self.triangles[i];
            let points = t.points.map(point);
            let surface = t.surface;
            for k in 0..3 {
                if self.triangles[i].contours & (1 << k) == 0 {
                    continue;
                }
                let (a, b) = (points[k], points[(k + 1) % 3]);
                if let Some((j, masque)) = bords.remove(&(surface, b, a)) {
                    self.triangles[j].contours &= !masque;
                    self.triangles[i].contours &= !(1 << k);
                } else {
                    bords.insert((surface, a, b), (i, 1u8 << k));
                }
            }
        }
    }

    /// Produit les chaussées, trottoirs, raccords de carrefours et lignes, indépendamment du relief.
    pub fn construire(reseau: &Reseau, geo: &GeoReseau, profils: &TableProfils) -> Self {
        let mut d = Self::default();
        let mut bouts = Vec::new();
        let mut troncon = |d: &mut Self, b: [&[P2]; 2], surface, priorite, couleur| {
            let debut = d.triangles.len();
            d.bande(b, surface, priorite, couleur);
            let fin = d.triangles.len();
            if fin > debut {
                bouts.push(debut);
                if fin > debut + 1 {
                    bouts.push(fin - 1);
                }
            }
        };
        let mut noeuds = BTreeMap::<_, (ClasseRoute, Surface)>::new();
        // Tronçons qui portent des lignes. Une ligne passe d'un tronçon à l'autre si leurs valeurs sont égales.
        let mut marques = BTreeMap::<Id, (ClasseRoute, Surface)>::new();
        for (id, g) in &geo.troncons {
            let Some(t) = reseau.troncons.get(id) else {
                continue;
            };
            let profil = profils.get(g.classe);
            let surface = crate::geometrie::surface_troncon(t, profil);
            for id in [t.de, t.vers] {
                let entree = noeuds.entry(id).or_insert((g.classe, surface));
                if g.classe > entree.0 {
                    *entree = (g.classe, surface);
                }
            }
            let rang = ClasseRoute::TOUTES
                .iter()
                .position(|c| *c == g.classe)
                .unwrap_or(0) as u32;
            if let Some(b) = g.bandes.first() {
                troncon(
                    &mut d,
                    [&b.gauche, &b.droite],
                    surface.code(),
                    10 + rang,
                    profil.couleur_plan,
                );
            }
            if a_trottoir(profil) {
                // Même emprise pleine sous la chaussée qu'au carrefour, pour partager
                // exactement la coupe transversale et éviter un filet de terrain.
                let gauche = g
                    .bandes
                    .iter()
                    .find(|b| b.nature == mcf_geo::NatureBande::CoteGauche);
                let droite = g
                    .bandes
                    .iter()
                    .find(|b| b.nature == mcf_geo::NatureBande::CoteDroit);
                if let (Some(gauche), Some(droite)) = (gauche, droite) {
                    troncon(
                        &mut d,
                        [&gauche.gauche, &droite.droite],
                        TROTTOIR.code(),
                        PRIORITE_TROTTOIR,
                        COULEUR_TROTTOIR,
                    );
                }
            }
            for b in &g.bandes {
                if b.nature == mcf_geo::NatureBande::TerrePlein {
                    d.bande([&b.gauche, &b.droite], 0, 60, [118, 150, 104]);
                }
            }
            if t.marquages
                && matches!(surface, Surface::Bitume | Surface::Beton | Surface::Paves)
                && profil.chaussee_m >= 4.0
            {
                marques.insert(*id, (g.classe, surface));
            }
        }
        d.marquages(reseau, geo, profils, &marques);
        let carrefours = d.triangles.len();
        for (nid, n) in &geo.noeuds {
            if let Some(&(classe, surface)) = noeuds.get(nid) {
                let profil = profils.get(classe);
                // Coins de trottoir : l'emprise du carrefour (chaussée + côtés), sous la chaussée.
                if a_trottoir(profil) {
                    d.polygone(
                        &n.carrefour.emprise,
                        TROTTOIR.code(),
                        PRIORITE_TROTTOIR,
                        COULEUR_TROTTOIR,
                    );
                }
                d.polygone(&n.carrefour.chaussee, surface.code(), 40, profil.couleur_plan);
                d.polygone(&n.ilot, 0, 70, [118, 150, 104]);
            }
        }
        d.souder(bouts.into_iter().chain(carrefours..d.triangles.len()));
        d
    }

    /// Répartit les triangles dans les tuiles du terrain, sans créer de tuiles hors carte.
    pub fn tuiles(
        &self,
        origine: P2,
        cote: f64,
        dimensions: (usize, usize),
    ) -> std::collections::BTreeMap<(usize, usize), Vec<usize>> {
        let mut r = std::collections::BTreeMap::<_, Vec<_>>::new();
        for (id, t) in self.triangles.iter().enumerate() {
            let [a, b] = t.bornes();
            let index = |v: f64, k: usize, n: usize| {
                (((v - origine[k]) / cote).floor().max(0.0) as usize).min(n.saturating_sub(1))
            };
            for z in index(a[1] - 0.5, 1, dimensions.1)..=index(b[1] + 0.5, 1, dimensions.1) {
                for x in index(a[0] - 0.5, 0, dimensions.0)..=index(b[0] + 0.5, 0, dimensions.0) {
                    let coin = [origine[0] + x as f64 * cote, origine[1] + z as f64 * cote];
                    if !t.touche_rectangle(
                        [coin[0] - 0.5, coin[1] - 0.5],
                        [coin[0] + cote + 0.5, coin[1] + cote + 0.5],
                    ) {
                        continue;
                    }
                    r.entry((x, z)).or_default().push(id);
                }
            }
        }
        r
    }

    /// Surface dominante au point, utile pour vérifier le dessin sans carte graphique.
    pub fn surface(&self, p: P2) -> Option<u8> {
        self.triangles
            .iter()
            .filter(|t| t.contient(p))
            .max_by_key(|t| t.priorite)
            .map(|t| t.surface)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Carte, Manifeste};

    #[test]
    fn joints_internes_sans_fondu_et_impasses_lissees() {
        for fin in [[70.0, 25.0], [0.0, 70.0], [70.0, 0.0]] {
            let mut c = Carte::nouvelle(Manifeste::nouveau("test", 256.0)).expect("carte");
            c.tracer_route(ClasseRoute::Rue, &[[-70.0, 0.0], [0.0, 0.0]], 0.0)
                .expect("bras");
            c.tracer_route(ClasseRoute::Rue, &[[0.0, 0.0], fin], 2.0)
                .expect("suite");
            if fin == [70.0, 0.0] {
                c.tracer_route(ClasseRoute::Rue, &[[0.0, -70.0], [0.0, 0.0]], 2.0)
                    .expect("T");
            }
            let g = c.derive().geo.clone();
            let d = DessinRoutes::construire(&c.reseau, &g, &c.manifeste.profils);
            for (id, t) in &c.reseau.troncons {
                for (depart, noeud) in [(true, t.de), (false, t.vers)] {
                    let coupe = g.troncons[id].section(depart);
                    for ([a, b], surface) in [(coupe.chaussee, Surface::Bitume), (coupe.emprise, TROTTOIR)] {
                        let joint = g.noeuds[&noeud].position == [0.0, 0.0];
                        let mut nb = 0;
                        for tri in d.triangles.iter().filter(|t| t.surface == surface.code()) {
                            for i in 0..3 {
                                let edge = [tri.points[i], tri.points[(i + 1) % 3]];
                                if edge == [a, b] || edge == [b, a] {
                                    nb += 1;
                                    assert_eq!(tri.contours & (1 << i) == 0, joint, "{fin:?} {edge:?}");
                                }
                            }
                        }
                        assert_eq!(nb, if joint { 2 } else { 1 });
                    }
                }
            }
        }
    }

    #[test]
    fn longue_diagonale_ne_remplit_pas_toute_la_carte() {
        let t = TriangleRoute {
            points: [[0.0, 0.0], [32000.0, 32000.0], [32000.0, 32006.0]],
            surface: 1,
            priorite: 10,
            contours: 7,
            couleur_plan: [0; 3],
        };
        assert!(t.touche_rectangle([1000.0, 1000.0], [1100.0, 1100.0]));
        assert!(!t.touche_rectangle([1000.0, 5000.0], [1100.0, 5100.0]));
        let dessin = DessinRoutes { triangles: vec![t] };
        let index = dessin.tuiles([0.0, 0.0], 512.0, (64, 64));
        assert!(
            index.len() < 200,
            "{} tuiles pour une diagonale, au lieu de 3969 avec le seul rectangle englobant",
            index.len()
        );
        assert!(index.contains_key(&(30, 30)));
        assert!(!index.contains_key(&(10, 50)));
    }

    #[test]
    fn routes_sans_modification_du_relief_et_marquages_fins() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("test", 256.0)).expect("carte");
        c.pinceau(crate::relief::Pinceau::Lever, [0.0, 0.0], 40.0, 12.0, 0.0);
        c.fin_trait();
        let source = c.relief.h.clone();
        let avant = c.derive().terrain.h.clone();
        let version = c.version_terrain();
        c.tracer_route(ClasseRoute::Route, &[[-70.0, 0.0], [70.0, 0.0]], 0.0)
            .expect("route");
        assert_eq!(c.derive().terrain.h, avant);
        assert_eq!(c.relief.h, source);
        assert_eq!(c.version_terrain(), version);
        let g = c.derive().geo.clone();
        let d = DessinRoutes::construire(&c.reseau, &g, &c.manifeste.profils);
        let rive = c.manifeste.profils.route.chaussee_m * 0.5 - 0.2;
        assert_eq!(d.surface([0.0, rive]), Some(BLANC));
        assert_eq!(d.surface([0.0, rive - 0.09]), Some(Surface::Bitume.code()));
        assert_eq!(d.surface([0.0, 5.0]), None);
        c.annuler();
        assert_eq!(c.derive().terrain.h, avant);
    }

    #[test]
    fn trottoirs_peints_le_long_des_rues_et_aux_carrefours() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("test", 256.0)).expect("carte");
        c.tracer_route(ClasseRoute::Rue, &[[-70.0, 0.0], [70.0, 0.0]], 0.0)
            .expect("rue");
        c.tracer_route(ClasseRoute::Rue, &[[0.0, -70.0], [0.0, 0.0]], 0.0)
            .expect("rue en T");
        c.tracer_route(ClasseRoute::Route, &[[-70.0, 60.0], [70.0, 60.0]], 0.0)
            .expect("route de campagne");
        let g = c.derive().geo.clone();
        let d = DessinRoutes::construire(&c.reseau, &g, &c.manifeste.profils);
        let rue = c.manifeste.profils.rue;
        let bord = rue.chaussee_m * 0.5;
        let milieu_trottoir = bord + rue.cote_m * 0.5;
        assert_eq!(d.surface([40.0, 0.0]), Some(Surface::Bitume.code()));
        assert_eq!(d.surface([40.0, milieu_trottoir]), Some(TROTTOIR.code()));
        assert_eq!(d.surface([40.0, -milieu_trottoir]), Some(TROTTOIR.code()));
        assert_eq!(
            d.surface([40.0, bord + rue.cote_m + 1.0]),
            None,
            "au-delà du trottoir : terrain"
        );
        // Coin du carrefour en T, côté nord (sans bras) : trottoir continu.
        assert_eq!(d.surface([0.0, milieu_trottoir]), Some(TROTTOIR.code()));
        // Route de campagne : accotement, pas de trottoir peint.
        let route = c.manifeste.profils.route;
        let accotement = route.chaussee_m * 0.5 + route.cote_m * 0.5;
        assert_eq!(d.surface([40.0, 60.0 + accotement]), None);
    }

    #[test]
    fn revetement_annulable_et_anciens_troncons_lus() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("test", 256.0)).expect("carte");
        let id = c
            .tracer_route(ClasseRoute::Route, &[[-70.0, 0.0], [70.0, 0.0]], 0.0)
            .expect("route")[0];
        let mut ancien = serde_json::to_value(&c.reseau).expect("JSON");
        for t in ancien["troncons"].as_object_mut().expect("tronçons").values_mut() {
            t.as_object_mut().expect("tronçon").remove("surface");
            t.as_object_mut().expect("tronçon").remove("marquages");
        }
        let ancien: Reseau = serde_json::from_value(ancien).expect("ancien réseau");
        assert!(ancien.troncons[&id].surface.is_none() && ancien.troncons[&id].marquages);
        c.modifier("Revêtement", |tx| {
            let t = tx.reseau().troncons.get_mut(&id).expect("route");
            t.surface = Some(Surface::Gravier);
            t.marquages = false;
            Ok(())
        })
        .expect("revêtement");
        let g = c.derive().geo.clone();
        let d = DessinRoutes::construire(&c.reseau, &g, &c.manifeste.profils);
        assert_eq!(d.surface([0.0, 0.0]), Some(Surface::Gravier.code()));
        assert!(d.triangles.iter().all(|t| t.surface != BLANC));
        let relu: Reseau =
            serde_json::from_str(&serde_json::to_string(&c.reseau).expect("JSON")).expect("réseau relu");
        assert_eq!(relu, c.reseau);
        c.annuler();
        assert!(c.reseau.troncons[&id].surface.is_none() && c.reseau.troncons[&id].marquages);
    }

    #[test]
    fn verrou_garde_le_dessin_et_bloque_les_gestes() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("test", 256.0)).expect("carte");
        let id = c
            .tracer_route(ClasseRoute::Route, &[[-70.0, 0.0], [0.0, 15.0], [70.0, 0.0]], 0.0)
            .expect("route")[0];
        let avant = c.derive().geo.clone();
        c.modifier("Verrouiller", |tx| {
            tx.reseau().troncons.get_mut(&id).expect("route").verrou = true;
            Ok(())
        })
        .expect("verrou");
        assert_eq!(c.derive().geo, avant);
        let noeud = c.reseau.troncons[&id].de;
        assert!(!c.reseau.deplacer_noeud(noeud, [-60.0, 0.0], &c.manifeste));
        assert!(!c.reseau.deplacer_point(id, 0, [0.0, 10.0], &c.manifeste));
        assert!(!c.reseau.supprimer_troncon(id));
        let relu: Reseau =
            serde_json::from_str(&serde_json::to_string(&c.reseau).expect("JSON")).expect("réseau");
        assert!(relu.troncons[&id].verrou);
        c.tracer_route(ClasseRoute::Rue, &[[-60.0, 90.0], [60.0, 90.0]], 0.0)
            .expect("autre route");
        let complet = crate::geometrie::calculer(&c.reseau, &c.manifeste.profils);
        assert_eq!(c.derive().geo, complet);
        c.annuler();
        c.annuler();
        assert!(!c.reseau.troncons[&id].verrou);
        assert!(c.reseau.deplacer_point(id, 0, [0.0, 10.0], &c.manifeste));
    }

    #[test]
    fn carrefour_rempli_et_courbe_continue() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("test", 512.0)).expect("carte");
        c.tracer_route(ClasseRoute::Rue, &[[-80.0, 0.0], [0.0, 0.0], [60.0, 60.0]], 0.0)
            .expect("courbe");
        c.tracer_route(ClasseRoute::Rue, &[[0.0, -80.0], [0.0, 70.0]], 2.0)
            .expect("croisement");
        let g = c.derive().geo.clone();
        let d = DessinRoutes::construire(&c.reseau, &g, &c.manifeste.profils);
        assert!(d.surface([0.0, 0.0]).is_some());
        for t in g.troncons.values() {
            for p in &t.axe_rogne {
                assert!(d.surface(*p).is_some(), "trou à {p:?}");
            }
        }
    }

    /// E-38 : un simple coude (nœud à deux bras de même classe) ne coupe plus les rives.
    /// Un vrai carrefour les coupe toujours.
    #[test]
    fn rives_continues_dans_un_coude() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("test", 512.0)).expect("carte");
        c.tracer_route(ClasseRoute::Route, &[[-70.0, 0.0], [0.0, 0.0]], 0.0)
            .expect("premier tronçon");
        // Coude d'environ 160° entre les deux bras, accroché au nœud (0, 0).
        c.tracer_route(ClasseRoute::Route, &[[0.0, 0.0], [70.0, 25.0]], 2.0)
            .expect("second tronçon");
        assert_eq!(
            c.reseau.noeuds.len(),
            3,
            "le second tronçon doit partir du nœud (0, 0)"
        );
        let g = c.derive().geo.clone();
        // E-38 bis : le coude n'a plus ni recul ni raccord (avant : ≈ 4,7 m de chaque côté).
        let coudes: Vec<_> = g.noeuds.values().filter(|n| n.coude).collect();
        assert_eq!(coudes.len(), 1, "le nœud (0, 0) doit être un coude");
        assert!(coudes[0].carrefour.chaussee.is_empty());
        assert!(
            g.troncons
                .values()
                .all(|t| t.recul_debut == 0.0 && t.recul_fin == 0.0)
        );
        let d = DessinRoutes::construire(&c.reseau, &g, &c.manifeste.profils);
        let rive = c.manifeste.profils.route.chaussee_m * 0.5 - 0.2;
        // Là où l'ancien raccord rognait les rives, sur le premier bras (droit jusqu'au coude) : les deux rives
        // sont peintes.
        for x in [-4.5, -2.0, -1.0] {
            assert_eq!(d.surface([x, rive]), Some(BLANC), "rive coupée à x = {x}");
            assert_eq!(d.surface([x, -rive]), Some(BLANC), "rive coupée à x = {x}");
        }
        // Un troisième bras fait un vrai carrefour : les rives s'arrêtent à son raccord.
        c.tracer_route(ClasseRoute::Route, &[[0.0, 0.0], [0.0, -70.0]], 2.0)
            .expect("troisième bras");
        let g = c.derive().geo.clone();
        let d = DessinRoutes::construire(&c.reseau, &g, &c.manifeste.profils);
        assert_ne!(
            d.surface([-1.0, -rive]),
            Some(BLANC),
            "rive peinte dans le carrefour"
        );
        assert!(g.noeuds.values().all(|n| !n.coude), "trois bras : pas un coude");
    }

    /// Le point `p` est-il sur la chaussée en bitume (aplats des tronçons et des carrefours, sans les lignes) ?
    fn sur_le_bitume(d: &DessinRoutes, p: P2) -> bool {
        d.triangles
            .iter()
            .any(|t| t.surface == Surface::Bitume.code() && t.contient(p))
    }

    /// E-38 bis : à un coude, aucune ligne ne sort de la chaussée, et la chaussée ne se rétrécit pas.
    /// Coudes de 175°, 160°, 140° et 121°, sur une route de campagne (sans trottoir) et sur une rue (trottoirs).
    #[test]
    fn chaussee_sous_les_rives_dans_un_coude() {
        for classe in [ClasseRoute::Route, ClasseRoute::Rue] {
            for deviation_deg in [5.0f64, 20.0, 40.0, 59.0] {
                let mut c = Carte::nouvelle(Manifeste::nouveau("test", 512.0)).expect("carte");
                c.tracer_route(classe, &[[-70.0, 0.0], [0.0, 0.0]], 0.0)
                    .expect("premier tronçon");
                let a = deviation_deg.to_radians();
                c.tracer_route(classe, &[[0.0, 0.0], [70.0 * a.cos(), 70.0 * a.sin()]], 2.0)
                    .expect("second tronçon");
                let cas = format!("{classe:?}, coude de {}°", 180.0 - deviation_deg);
                assert_eq!(c.reseau.noeuds.len(), 3, "{cas} : un seul nœud partagé");
                let g = c.derive().geo.clone();
                let noeud = g
                    .noeuds
                    .iter()
                    .find(|(_, n)| n.coude)
                    .map(|(id, _)| *id)
                    .unwrap_or_else(|| panic!("{cas} : pas de coude"));
                let profil = c.manifeste.profils.get(classe);
                let d = DessinRoutes::construire(&c.reseau, &g, &c.manifeste.profils);
                // 1. Chaque sommet et chaque centre de chaque triangle de ligne est sur le bitume.
                let mut lignes = 0;
                for t in d.triangles.iter().filter(|t| t.surface == BLANC) {
                    let [p, q, r] = t.points;
                    let centre = [(p[0] + q[0] + r[0]) / 3.0, (p[1] + q[1] + r[1]) / 3.0];
                    for x in [p, q, r, centre] {
                        assert!(sur_le_bitume(&d, x), "{cas} : ligne hors de la chaussée en {x:?}");
                    }
                    lignes += 1;
                }
                assert!(lignes > 0, "{cas} : aucune ligne peinte");
                // 2. Les deux tronçons ont la même section au nœud (onglet partagé, aucun trou), et elle est au moins
                // aussi large que la chaussée.
                let sections: Vec<[P2; 2]> = c
                    .reseau
                    .troncons
                    .iter()
                    .map(|(id, t)| {
                        let b = &g.troncons[id].bandes[0];
                        let i = if t.de == noeud { 0 } else { b.gauche.len() - 1 };
                        let mut s = [b.gauche[i], b.droite[i]];
                        s.sort_by(|u, v| u[0].total_cmp(&v[0]).then(u[1].total_cmp(&v[1])));
                        s
                    })
                    .collect();
                assert_eq!(sections.len(), 2);
                for (a, b) in sections[0].into_iter().zip(sections[1]) {
                    let ecart = mcf_geo::distance(a, b);
                    assert!(ecart < 1e-6, "{cas} : sections écartées de {ecart} m au coude");
                }
                let largeur = mcf_geo::distance(sections[0][0], sections[0][1]);
                assert!(
                    largeur >= profil.chaussee_m - 1e-9,
                    "{cas} : chaussée de {largeur} m au coude, pour {} m",
                    profil.chaussee_m
                );
                // 3. Pas de rétrécissement : de part et d'autre du nœud, sur la bissectrice et le long des bras, le bitume
                // couvre toute la demi-largeur (à 5 cm du bord).
                let demi = profil.chaussee_m * 0.5 - 0.05;
                let bis = [
                    (sections[0][0][0] - sections[0][1][0]),
                    (sections[0][0][1] - sections[0][1][1]),
                ];
                let l = (bis[0] * bis[0] + bis[1] * bis[1]).sqrt();
                for s in [-1.0, 1.0] {
                    let p = [s * bis[0] / l * demi, s * bis[1] / l * demi];
                    assert!(sur_le_bitume(&d, p), "{cas} : trou au coude en {p:?}");
                }
                for x in [-6.0, -3.0, -1.0] {
                    for y in [-demi, demi] {
                        assert!(
                            sur_le_bitume(&d, [x, y]),
                            "{cas} : chaussée rétrécie en ({x}, {y})"
                        );
                    }
                }
            }
        }
    }
}

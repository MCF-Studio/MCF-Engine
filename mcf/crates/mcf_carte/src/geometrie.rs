//! Géométrie dérivée du réseau : axes discrétisés, reculs aux carrefours, bandes des tronçons, polygones des
//! carrefours et ronds-points. Recalculée à chaque modification ; jamais enregistrée.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use mcf_geo::{Bande, Bras, Carrefour, ClasseRoute, P2, TableProfils, distance};

use crate::ids::Id;
use crate::reseau::Reseau;

/// Rayon des arrondis de bordure aux carrefours (m).
pub const RAYON_BORDURE_M: f64 = 4.0;
/// Largeur de l'anneau d'un rond-point (m).
pub const ANNEAU_M: f64 = 8.0;

/// Géométrie d'un tronçon.
#[derive(Debug, Clone, PartialEq)]
pub struct GeoTroncon {
    /// Entrées exactes du calcul de l'axe, pour réutiliser une route verrouillée sans arrondir ses points à nouveau.
    controle: (Vec<P2>, Vec<f64>),
    /// Classe.
    pub classe: ClasseRoute,
    /// Axe complet discrétisé (de nœud à nœud).
    pub axe: Vec<P2>,
    /// Longueur de l'axe complet (m).
    pub longueur: f64,
    /// Recul au départ (m le long de l'axe).
    pub recul_debut: f64,
    /// Recul à l'arrivée.
    pub recul_fin: f64,
    /// Axe raccourci des reculs : c'est lui qui porte les bandes.
    pub axe_rogne: Vec<P2>,
    /// Bandes du profil le long de `axe_rogne`.
    pub bandes: Vec<Bande>,
}

impl GeoTroncon {
    /// Section de raccord partagée avec le carrefour, dans le sens sortant du nœud.
    pub fn section(&self, depart: bool) -> mcf_geo::SectionBras {
        let axe = &self.axe_rogne;
        let i = if depart { 0 } else { axe.len() - 1 };
        let j = if depart { 1 } else { i - 1 };
        let chaussee = &self.bandes[0];
        let gauche = self
            .bandes
            .iter()
            .find(|b| b.nature == mcf_geo::NatureBande::CoteGauche)
            .unwrap_or(chaussee);
        let droite = self
            .bandes
            .iter()
            .find(|b| b.nature == mcf_geo::NatureBande::CoteDroit)
            .unwrap_or(chaussee);
        let orienter = |a, b| if depart { [a, b] } else { [b, a] };
        mcf_geo::SectionBras {
            direction: direction(axe[i], axe[j]),
            chaussee: orienter(chaussee.gauche[i], chaussee.droite[i]),
            emprise: orienter(gauche.gauche[i], droite.droite[i]),
        }
    }

    /// Abscisse sur l'axe complet du point `i` de `axe_rogne`.
    pub fn abscisses_rognees(&self) -> Vec<f64> {
        let mut d = self.recul_debut;
        let mut v = Vec::with_capacity(self.axe_rogne.len());
        for (i, p) in self.axe_rogne.iter().enumerate() {
            if i > 0 {
                d += distance(self.axe_rogne[i - 1], *p);
            }
            v.push(d);
        }
        v
    }
}

/// Géométrie d'un nœud.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GeoNoeud {
    /// Position.
    pub position: P2,
    /// Polygones de chaussée et d'emprise (vides si inutiles).
    pub carrefour: Carrefour,
    /// Îlot central d'un rond-point.
    pub ilot: Vec<P2>,
}

/// Géométrie du réseau.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GeoReseau {
    /// Par tronçon.
    pub troncons: BTreeMap<Id, GeoTroncon>,
    /// Par nœud.
    pub noeuds: BTreeMap<Id, GeoNoeud>,
}

/// Cercle de `r` autour de `c`. Sinus et cosinus de `libm` : mêmes bits sous Windows et Linux (E-36, le terrain
/// dérivé sert au serveur).
fn cercle(c: P2, r: f64) -> Vec<P2> {
    let n = ((TAU * r / 1.5).ceil() as usize).clamp(16, 128);
    (0..n)
        .map(|k| {
            let a = TAU * k as f64 / n as f64;
            [c[0] + r * libm::cos(a), c[1] + r * libm::sin(a)]
        })
        .collect()
}

fn direction(a: P2, b: P2) -> P2 {
    let l = distance(a, b).max(1e-12);
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

/// Calcule toute la géométrie du réseau.
pub fn calculer(reseau: &Reseau, profils: &TableProfils) -> GeoReseau {
    calculer_depuis(reseau, profils, None)
}

/// Conserve les axes verrouillés inchangés. Les raccords restent recalculés pour accepter les nouvelles rues.
pub fn calculer_depuis(reseau: &Reseau, profils: &TableProfils, precedent: Option<&GeoReseau>) -> GeoReseau {
    let mut geo = GeoReseau::default();
    for (id, t) in &reseau.troncons {
        let Some(controle) = reseau.controle(t) else {
            continue;
        };
        let ancien = precedent
            .and_then(|g| g.troncons.get(id))
            .filter(|g| t.verrou && g.controle == controle);
        let axe = ancien.map_or_else(
            || mcf_geo::discretiser(&controle.0, &controle.1, mcf_geo::ECART_CORDE_M),
            |g| g.axe.clone(),
        );
        if axe.len() < 2 {
            continue;
        }
        geo.troncons.insert(
            *id,
            GeoTroncon {
                controle,
                classe: t.classe,
                longueur: mcf_geo::longueur(&axe),
                axe,
                recul_debut: 0.0,
                recul_fin: 0.0,
                axe_rogne: Vec::new(),
                bandes: Vec::new(),
            },
        );
    }
    // Bras de chaque nœud : (tronçon, départ ?).
    let mut bras: BTreeMap<Id, Vec<(Id, bool)>> = BTreeMap::new();
    for (id, t) in &reseau.troncons {
        if geo.troncons.contains_key(id) {
            bras.entry(t.de).or_default().push((*id, true));
            bras.entry(t.vers).or_default().push((*id, false));
        }
    }
    for (nid, n) in &reseau.noeuds {
        let liste = bras.get(nid).cloned().unwrap_or_default();
        let mut g = GeoNoeud {
            position: n.position,
            ..Default::default()
        };
        if let Some(r_ilot) = n.rond_point_m.filter(|_| !liste.is_empty()) {
            let r_ext = r_ilot + ANNEAU_M;
            let cote = liste
                .iter()
                .map(|(t, _)| profils.get(geo.troncons[t].classe).cote_m)
                .fold(0.0, f64::max);
            g.carrefour = Carrefour {
                reculs: vec![r_ext; liste.len()],
                chaussee: cercle(n.position, r_ext),
                emprise: cercle(n.position, r_ext + cote),
            };
            g.ilot = cercle(n.position, r_ilot);
        } else {
            let b: Vec<Bras> = liste
                .iter()
                .map(|(t, depart)| {
                    let gt = &geo.troncons[t];
                    let a = &gt.axe;
                    let d = if *depart {
                        direction(a[0], a[1])
                    } else {
                        direction(a[a.len() - 1], a[a.len() - 2])
                    };
                    Bras {
                        direction: d,
                        profil: *profils.get(gt.classe),
                        recul_max: gt.longueur * 0.45,
                    }
                })
                .collect();
            g.carrefour.reculs = mcf_geo::reculs_carrefour(&b, RAYON_BORDURE_M);
        }
        for ((t, depart), recul) in liste.iter().zip(&g.carrefour.reculs) {
            if let Some(gt) = geo.troncons.get_mut(t) {
                let recul = recul.min(gt.longueur * 0.45);
                if *depart {
                    gt.recul_debut = recul;
                } else {
                    gt.recul_fin = recul;
                }
            }
        }
        geo.noeuds.insert(*nid, g);
    }
    for gt in geo.troncons.values_mut() {
        gt.axe_rogne = mcf_geo::rogner(&gt.axe, gt.recul_debut, gt.recul_fin);
        gt.bandes = mcf_geo::bandes(&gt.axe_rogne, profils.get(gt.classe));
    }
    // Les coupes d'un bras courbe sont sur sa polyligne, et non sur sa tangente initiale.
    // Employer leurs bords exacts pour le remplissage ; mêmes sections en Plan, en 3D et au terrassement.
    for (nid, liste) in &bras {
        if reseau.noeuds[nid].rond_point_m.is_some() {
            continue;
        }
        let sections: Vec<_> = liste
            .iter()
            .map(|(id, depart)| geo.troncons[id].section(*depart))
            .collect();
        let n = geo.noeuds.get_mut(nid).expect("nœud du réseau calculé");
        let (chaussee, emprise) = mcf_geo::raccorder_sections(n.position, &sections);
        n.carrefour.chaussee = chaussee;
        n.carrefour.emprise = emprise;
    }
    geo
}

impl GeoReseau {
    /// Tronçon sous le point `p` (dans son emprise), le plus proche de son axe.
    pub fn troncon_sous(&self, p: P2, profils: &TableProfils) -> Option<Id> {
        self.troncons
            .iter()
            .map(|(id, g)| {
                (
                    *id,
                    mcf_geo::distance_polyligne(p, &g.axe),
                    profils.get(g.classe).emprise_m() * 0.5,
                )
            })
            .filter(|(_, d, w)| d <= w)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _, _)| id)
    }

    /// Tronçon le plus proche de `p` à moins de `marge_m` de son axe (ou sur son emprise si elle est plus large) :
    /// pour cliquer une route dans un Plan dézoomé, où un pixel vaut des dizaines de mètres.
    pub fn troncon_proche(&self, p: P2, profils: &TableProfils, marge_m: f64) -> Option<Id> {
        self.troncons
            .iter()
            .map(|(id, g)| {
                (
                    *id,
                    mcf_geo::distance_polyligne(p, &g.axe),
                    (profils.get(g.classe).emprise_m() * 0.5).max(marge_m),
                )
            })
            .filter(|(_, d, w)| d <= w)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _, _)| id)
    }

    /// Le point est-il sur une chaussée, un trottoir ou un carrefour ?
    pub fn sur_emprise(&self, p: P2, profils: &TableProfils) -> bool {
        self.troncon_sous(p, profils).is_some()
            || self.noeuds.values().any(|n| {
                !n.carrefour.emprise.is_empty() && mcf_geo::polygone::contient(&n.carrefour.emprise, p)
            })
    }

    /// Polygones d'emprise de tout le réseau (quads des bandes et carrefours), pour les tests de collision.
    pub fn polygones_emprise(&self) -> Vec<Vec<P2>> {
        let mut v: Vec<Vec<P2>> = Vec::new();
        for g in self.troncons.values() {
            for b in &g.bandes {
                v.extend(b.quads().map(|q| q.to_vec()));
            }
        }
        for n in self.noeuds.values() {
            if !n.carrefour.emprise.is_empty() {
                v.push(n.carrefour.emprise.clone());
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifeste::Manifeste;

    #[test]
    fn intersections_reelles_kavala_remplies_jusqu_aux_coupes() {
        #[derive(serde::Deserialize)]
        struct Cas {
            cibles: Vec<Id>,
            reseau: Reseau,
        }
        let cas: Cas = serde_json::from_str(include_str!("../tests/donnees/intersections_kavala.json"))
            .expect("réseau de régression");
        let m = Manifeste::nouveau("Kavala", 32000.);
        cas.reseau.valider(&m).expect("réseau valide");
        let g = calculer(&cas.reseau, &m.profils);
        let couvert = |poly: &[P2], p: P2| {
            mcf_geo::polygone::contient(poly, p)
                || poly
                    .iter()
                    .zip(poly.iter().cycle().skip(1))
                    .take(poly.len())
                    .any(|(a, b)| mcf_geo::distance_segment(p, *a, *b) < 1e-6)
        };
        for id in cas.cibles {
            let n = &g.noeuds[&id];
            assert!(
                mcf_geo::polygone::est_simple(&n.carrefour.chaussee),
                "chaussée {id}"
            );
            assert!(
                mcf_geo::polygone::est_simple(&n.carrefour.emprise),
                "emprise {id}"
            );
            for (tid, t) in &cas.reseau.troncons {
                if t.de != id && t.vers != id {
                    continue;
                }
                let section = g.troncons[tid].section(t.de == id);
                for (poly, bords) in [
                    (&n.carrefour.chaussee, section.chaussee),
                    (&n.carrefour.emprise, section.emprise),
                ] {
                    // Toute la section doit appartenir au centre, pas seulement son milieu.
                    for i in 0..=10 {
                        let u = i as f64 / 10.;
                        let p = [
                            bords[0][0] + (bords[1][0] - bords[0][0]) * u,
                            bords[0][1] + (bords[1][1] - bords[0][1]) * u,
                        ];
                        assert!(couvert(poly, p), "raccord {id}/{tid}, point {p:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn croisement_recule_les_rubans() {
        let m = Manifeste::nouveau("t", 1024.0);
        let mut r = Reseau::default();
        r.tracer(ClasseRoute::Rue, &[[-100.0, 0.0], [100.0, 0.0]], 2.0, &m)
            .expect("1");
        r.tracer(ClasseRoute::Rue, &[[0.0, -100.0], [0.0, 100.0]], 2.0, &m)
            .expect("2");
        let g = calculer(&r, &m.profils);
        let centre = r.noeud_proche([0.0, 0.0], 0.01).expect("centre");
        let c = &g.noeuds[&centre];
        assert!(!c.carrefour.emprise.is_empty());
        for gt in g.troncons.values() {
            // Chaque tronçon touche le carrefour d'un côté (recul 7 + 4 m) et une impasse de l'autre (0).
            let reculs = [gt.recul_debut, gt.recul_fin];
            assert!(reculs.contains(&0.0) && reculs.iter().any(|r| (r - 11.0).abs() < 1e-9));
            assert_eq!(gt.bandes.len(), 3);
        }
        assert!(g.sur_emprise([0.0, 0.0], &m.profils));
        assert!(g.sur_emprise([50.0, 6.9], &m.profils));
        assert!(!g.sur_emprise([50.0, 7.1], &m.profils));
    }
}

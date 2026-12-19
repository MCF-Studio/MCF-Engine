//! Vitrines : panneaux cassables des bâtiments (`destruction.md` § 4.4, `objets-dynamiques.md` § 2).
//!
//! Une vitrine est une pièce d'un bâtiment, pas un objet posé. `mcf_monde` lit l'extra glTF `mcf_cassable` et
//! liste les panneaux ([`mcf_monde::Monde::panneaux`], monde construit avec `Options::panneaux_cassables`). Leurs
//! maillages ne sont alors plus dans les murs fixes du monde : [`Vitrines`] tient leur collision.
//!
//! ```text
//! let avis = vitrines.ajouter_monde(monde.panneaux(), &mut obstacles, |id| carte_connait(id));
//! // Véhicules : rien de plus, les panneaux sont dans `obstacles` (même chaîne que le lampadaire).
//! // Piéton, au serveur : composer le contact du monde avec celui des panneaux.
//! let contact = vitrines.capsule(&table, pied, tete, rayon);
//! ```
//!
//! Règles :
//! - **Le serveur seul décide.** Un panneau s'ouvre par un choc de véhicule calculé par le serveur
//!   ([`crate::Obstacles::apres_pas`]). Aucun message d'un client ne parle d'un panneau.
//! - **Aucune table en plus, aucun format réseau en plus.** Un panneau est un objet de la [`TableEtats`] à une
//!   pièce ([`crate::PIECE_PANNEAU`]). Intact : pas de ligne. Ouvert : une ligne, la pièce retirée, écrite au même
//!   pas fixe que la rupture. Génération, révision, remise, événements et trames : ceux des autres objets.
//! - **Identité** : [`id_panneau`], empreinte FNV-1a 64 bits de (`Id` du bâtiment, indice du nœud). Même calcul
//!   au serveur et au client.
//! - **Un panneau refusé reste un mur.** Empreinte déjà prise, seuil hors bornes : le panneau est gardé comme un
//!   mur fixe, pour les piétons et pour les véhicules, et il ne s'ouvre jamais. Une erreur de contenu ne fait
//!   jamais un trou.
//! - **Ordre fixe** : `BTreeMap` partout ; à profondeur égale, le contact du plus petit identifiant.
//!
//! Pas dans le lot 1 : état « fissuré », balles, piéton qui casse, rendu et éclats (étape 9).

use std::collections::BTreeMap;

use mcf_carte::Id;
use mcf_monde::{ContactObb, Obb, PANNEAUX_PAR_MONDE_MAX, PanneauCollision, glb::BORNES_SEUIL_PANNEAU_NS};
use thiserror::Error;

use crate::{
    etat::{EtatObjet, TableEtats},
    obstacles::{ErreurObstacle, MONDE_MAX_M, Obstacles, case_de, cases_proches, rayon},
};

/// Nombre maximal de panneaux connus, murs compris : le plafond d'un monde.
pub const PANNEAUX_MAX: usize = PANNEAUX_PAR_MONDE_MAX;
/// Bornes du seuil de rupture d'un panneau (N·s) : celles de la fiche d'un objet cassable.
pub const BORNES_SEUIL_NS: (f64, f64) = BORNES_SEUIL_PANNEAU_NS;

/// Avis de refus rendus par [`Vitrines::ajouter_monde`], au plus. Puis une ligne donne le total des autres.
const AVIS_MAX: usize = 64;
/// Essais pour trouver l'identifiant de plan d'un panneau gardé comme mur. Plus que le nombre d'identifiants
/// connus de [`Obstacles`] et de [`Vitrines`] ensemble : un identifiant libre existe toujours.
const SELS_MAX: u64 = 1 << 20;
/// Après ce nombre d'essais, l'identifiant de plan d'un mur peut être celui d'un élément de la carte : ce plan
/// n'entre jamais dans la table.
const SELS_HORS_CARTE: u64 = 16;

/// Identifiant d'un panneau cassable : empreinte FNV-1a 64 bits de l'`Id` du bâtiment (8 octets, petit-boutiste)
/// puis de l'indice du nœud dans le `.glb` (8 octets, petit-boutiste). C'est son identité dans la
/// [`TableEtats`] et sur le réseau. Le serveur et le client font le même calcul.
pub fn id_panneau(batiment: Id, indice_noeud: usize) -> Id {
    empreinte(batiment, indice_noeud, 0)
}

/// Empreinte FNV-1a 64 bits de (`batiment`, `indice_noeud`), puis de `sel` s'il n'est pas nul.
fn empreinte(batiment: Id, indice_noeud: usize, sel: u64) -> Id {
    const BASE: u64 = 0xcbf2_9ce4_8422_2325;
    const PREMIER: u64 = 0x0000_0100_0000_01b3;
    let melanger = |h: u64, octets: [u8; 8]| {
        octets
            .iter()
            .fold(h, |h, o| (h ^ u64::from(*o)).wrapping_mul(PREMIER))
    };
    let mut h = melanger(BASE, batiment.0.to_le_bytes());
    h = melanger(h, (indice_noeud as u64).to_le_bytes());
    if sel != 0 {
        h = melanger(h, sel.to_le_bytes());
    }
    Id(h)
}

/// Refus d'un panneau par [`Vitrines::ajouter`]. Le panneau refusé est gardé comme un mur fixe, sauf pour
/// [`ErreurVitrine::Boite`] et [`ErreurVitrine::TropDePanneaux`], qu'un monde ne produit pas.
#[derive(Debug, Clone, Copy, PartialEq, Error)]
pub enum ErreurVitrine {
    /// La boîte n'est pas utilisable : nombre non fini, hors du monde, ou côté nul. Rien n'est posé : ce panneau
    /// ne vient pas d'un monde ([`mcf_monde::Monde::panneaux`] ne rend pas cette boîte).
    #[error("boîte du panneau refusée (nombre non fini, hors du monde ou côté nul) : rien n'est posé")]
    Boite,
    /// Le nombre de panneaux a atteint [`PANNEAUX_MAX`]. Rien n'est posé : un monde n'en donne pas plus.
    #[error("trop de panneaux (plafond : {0}) : rien n'est posé")]
    TropDePanneaux(usize),
    /// Le seuil de rupture est hors de [`BORNES_SEUIL_NS`].
    #[error("seuil de rupture de {0} N·s hors bornes")]
    Seuil(f64),
    /// L'empreinte du panneau vaut zéro : identifiant réservé.
    #[error("identifiant nul")]
    IdNul,
    /// L'empreinte du panneau est déjà l'identifiant d'un élément de la carte, d'un objet cassable ou d'un autre
    /// panneau.
    #[error("identifiant {0} déjà pris")]
    IdPris(Id),
    /// [`Obstacles`] refuse le panneau : il est un mur pour les piétons seulement, les véhicules ne le voient pas.
    /// Cause possible : plusieurs [`Vitrines`] pour un seul [`Obstacles`].
    #[error("obstacles : {0} : le panneau est un mur pour les piétons seulement")]
    Obstacle(ErreurObstacle),
}

/// Panneau connu de [`Vitrines`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Panneau {
    /// Identifiant : celui de la table et du réseau ([`id_panneau`]), et celui du plan pour les véhicules. Pour un
    /// mur ([`Panneau::mur`]) : identifiant de plan seulement, jamais dans la table.
    pub id: Id,
    /// Bâtiment.
    pub batiment: Id,
    /// Indice du nœud dans le `.glb` du modèle.
    pub indice_noeud: usize,
    /// Boîte du panneau intact, repère du monde.
    pub boite: Obb,
    /// Seuil de rupture (N·s). Infini pour un mur.
    pub seuil_ns: f32,
    /// Panneau refusé, gardé comme un mur fixe : il ne s'ouvre jamais.
    pub mur: bool,
}

/// Panneaux cassables des bâtiments, vus par les piétons. Les véhicules les voient par [`Obstacles`].
#[derive(Debug, Clone, Default)]
pub struct Vitrines {
    panneaux: BTreeMap<Id, Panneau>,
    /// Grille de recherche : identifiants des panneaux de chaque case, triés. Un panneau est dans une seule
    /// case, celle du centre de sa boîte.
    cases: BTreeMap<(i32, i32), Vec<Id>>,
    /// Plus grand rayon d'un panneau autour du centre de sa boîte (m). Il ne diminue pas.
    rayon_max_m: f64,
    murs: usize,
}

impl Vitrines {
    /// Aucun panneau.
    pub fn new() -> Self {
        Self::default()
    }

    /// Nombre de panneaux connus, murs compris.
    pub fn len(&self) -> usize {
        self.panneaux.len()
    }

    /// Aucun panneau connu.
    pub fn is_empty(&self) -> bool {
        self.panneaux.is_empty()
    }

    /// Nombre de panneaux refusés, gardés comme des murs fixes.
    pub const fn murs(&self) -> usize {
        self.murs
    }

    /// Panneau `id`.
    pub fn panneau(&self, id: Id) -> Option<&Panneau> {
        self.panneaux.get(&id)
    }

    /// Panneaux, triés par identifiant.
    pub fn panneaux(&self) -> impl Iterator<Item = &Panneau> {
        self.panneaux.values()
    }

    /// Le panneau `id` est-il solide dans l'état de `table` ? Oui s'il est intact, ou s'il est un mur. Panneau
    /// inconnu : non.
    pub fn solide(&self, id: Id, table: &TableEtats) -> bool {
        self.panneaux
            .get(&id)
            .is_some_and(|p| p.mur || table.etat(id) == EtatObjet::Intact)
    }

    /// Ajoute les panneaux d'un monde ([`mcf_monde::Monde::panneaux`]). Rend les avis de refus (bâtiment, nœud,
    /// raison), 64 au plus, puis une ligne avec le nombre des autres. Voir [`Vitrines::ajouter`].
    pub fn ajouter_monde(
        &mut self,
        panneaux: &[PanneauCollision],
        obstacles: &mut Obstacles,
        pris: impl Fn(Id) -> bool,
    ) -> Vec<String> {
        let mut avis = Vec::new();
        let mut en_trop = 0_usize;
        for p in panneaux {
            let Err(erreur) = self.ajouter(p, obstacles, &pris) else {
                continue;
            };
            if avis.len() < AVIS_MAX {
                avis.push(format!(
                    "panneau cassable refusé, bâtiment {}, nœud « {} » (nodes[{}]) : {erreur}",
                    p.batiment, p.noeud, p.indice_noeud
                ));
            } else {
                en_trop += 1;
            }
        }
        if en_trop > 0 {
            avis.push(format!("{en_trop} autres panneaux cassables refusés"));
        }
        avis
    }

    /// Ajoute un panneau du monde et le donne à `obstacles` pour les véhicules. Rend son identifiant
    /// ([`id_panneau`]).
    ///
    /// `pris(id)` : l'identifiant est-il déjà celui d'un élément de la carte ? Les objets cassables sont à
    /// ajouter à `obstacles` avant les panneaux : un identifiant connu de `obstacles` est pris aussi.
    ///
    /// Refus : voir [`ErreurVitrine`]. Le panneau refusé pour son seuil ou pour son identifiant est gardé comme un
    /// mur fixe, solide pour les piétons et pour les véhicules.
    pub fn ajouter(
        &mut self,
        panneau: &PanneauCollision,
        obstacles: &mut Obstacles,
        pris: impl Fn(Id) -> bool,
    ) -> Result<Id, ErreurVitrine> {
        let boite = panneau.obb;
        // Un nombre non fini rend chaque comparaison fausse : il est refusé aussi.
        let utilisable = boite.centre.iter().all(|x| x.abs() <= MONDE_MAX_M)
            && boite.axes.iter().flatten().all(|x| x.is_finite())
            && boite.demi.iter().all(|x| *x > 0.0 && *x <= MONDE_MAX_M);
        if !utilisable {
            return Err(ErreurVitrine::Boite);
        }
        if self.panneaux.len() >= PANNEAUX_MAX {
            return Err(ErreurVitrine::TropDePanneaux(PANNEAUX_MAX));
        }
        let id = id_panneau(panneau.batiment, panneau.indice_noeud);
        let seuil = panneau.seuil_rupture_ns;
        let refus = if !(BORNES_SEUIL_NS.0..=BORNES_SEUIL_NS.1).contains(&seuil) {
            Some(ErreurVitrine::Seuil(seuil))
        } else if id.0 == 0 {
            Some(ErreurVitrine::IdNul)
        } else if !self.libre(obstacles, id) || pris(id) {
            Some(ErreurVitrine::IdPris(id))
        } else {
            None
        };
        let (id, seuil_ns) = match refus {
            None => (id, seuil as f32),
            // Mur : un identifiant de plan libre pour les véhicules, et un seuil infini.
            Some(_) => {
                let plan = (1..=SELS_MAX)
                    .map(|sel| (sel, empreinte(panneau.batiment, panneau.indice_noeud, sel)))
                    .find(|(sel, plan)| {
                        self.libre(obstacles, *plan) && (*sel > SELS_HORS_CARTE || !pris(*plan))
                    })
                    .map(|(_, plan)| plan);
                let Some(plan) = plan else {
                    // Plus d'un million d'empreintes prises : impossible, les deux tables ont moins d'entrées.
                    return Err(ErreurVitrine::Boite);
                };
                (plan, f32::INFINITY)
            }
        };
        let pose = obstacles.ajouter_panneau(id, &boite, seuil_ns);
        // Refus de `obstacles` : le panneau est un mur pour les piétons.
        self.garder(Panneau {
            id,
            batiment: panneau.batiment,
            indice_noeud: panneau.indice_noeud,
            boite,
            seuil_ns: if pose.is_ok() { seuil_ns } else { f32::INFINITY },
            mur: refus.is_some() || pose.is_err(),
        });
        match (pose, refus) {
            (Err(e), _) => Err(ErreurVitrine::Obstacle(e)),
            (Ok(()), Some(refus)) => Err(refus),
            (Ok(()), None) => Ok(id),
        }
    }

    /// L'identifiant `id` est-il libre : non nul, inconnu de `obstacles` et de `self` ?
    fn libre(&self, obstacles: &Obstacles, id: Id) -> bool {
        id.0 != 0 && !obstacles.contient(id) && !self.panneaux.contains_key(&id)
    }

    fn garder(&mut self, panneau: Panneau) {
        let case = case_de(panneau.boite.centre[0], panneau.boite.centre[2]);
        let liste = self.cases.entry(case).or_default();
        if let Err(place) = liste.binary_search(&panneau.id) {
            liste.insert(place, panneau.id);
        }
        self.rayon_max_m = self.rayon_max_m.max(rayon(&panneau.boite));
        self.murs += usize::from(panneau.mur);
        self.panneaux.insert(panneau.id, panneau);
    }

    /// Ajoute à `sortie` les panneaux solides (intacts, ou murs) qui peuvent toucher `boite`, dans l'état de
    /// `table` : identifiant et boîte. Le tri est large (sphères englobantes) : le jeu fait ensuite son contact
    /// exact. Ordre fixe : par case, puis par identifiant.
    pub fn panneaux_solides_dans(&self, table: &TableEtats, boite: &Obb, sortie: &mut Vec<(Id, Obb)>) {
        let portee = rayon(boite);
        self.proches(table, boite.centre, portee, |p| {
            let ecart = p
                .boite
                .centre
                .iter()
                .zip(&boite.centre)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt();
            if ecart <= portee + rayon(&p.boite) {
                sortie.push((p.id, p.boite));
            }
        });
    }

    /// Contact le plus profond de la capsule d'axe `[a, b]` et de rayon `rayon_m` avec les panneaux solides, dans
    /// l'état de `table` : identifiant du panneau et contact ([`Obb::capsule`]). À profondeur égale : le plus
    /// petit identifiant. Le jeu compose ce contact avec celui du monde, comme pour les portes. Valeur non finie
    /// ou rayon nul : `None`.
    pub fn capsule(
        &self,
        table: &TableEtats,
        a: [f64; 3],
        b: [f64; 3],
        rayon_m: f64,
    ) -> Option<(Id, ContactObb)> {
        if !(rayon_m > 0.0 && rayon_m.is_finite()) {
            return None;
        }
        let milieu = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * (a[2] + b[2])];
        let demi_longueur = 0.5 * a.iter().zip(&b).map(|(x, y)| (x - y).powi(2)).sum::<f64>().sqrt();
        let mut meilleur: Option<(Id, ContactObb)> = None;
        self.proches(table, milieu, demi_longueur + rayon_m, |p| {
            let Some(contact) = p.boite.capsule(a, b, rayon_m) else {
                return;
            };
            let remplace = meilleur.as_ref().is_none_or(|(id, m)| {
                contact.profondeur > m.profondeur || (contact.profondeur >= m.profondeur && p.id < *id)
            });
            if remplace {
                meilleur = Some((p.id, contact));
            }
        });
        meilleur
    }

    /// Appelle `lire` pour chaque panneau solide dont le centre est à `portee` m, plus le plus grand rayon d'un
    /// panneau, du point `centre` au plus (distance sur le plan horizontal, par cases).
    fn proches(&self, table: &TableEtats, centre: [f64; 3], portee: f64, mut lire: impl FnMut(&Panneau)) {
        if self.panneaux.is_empty() {
            return;
        }
        let portee = portee + self.rayon_max_m;
        cases_proches(&self.cases, centre[0], centre[2], portee, |ids: &[Id]| {
            for id in ids {
                if let Some(p) = self.panneaux.get(id)
                    && (p.mur || table.etat(*id) == EtatObjet::Intact)
                {
                    lire(p);
                }
            }
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{collections::BTreeSet, sync::Arc};

    use bevy::math::{Quat, Vec3};
    use mcf_monde::{
        LimitesGlb,
        glb::{EPAISSEUR_PANNEAU_MIN_M, lire_modele_panneaux_octets},
    };
    use mcf_vehicule::{
        Boite, Commandes, Fiche as FicheVehicule, Preferences, Sol, SolAvecBoites, Vehicule, fiche::BERLINE,
    };

    use super::*;
    use crate::{
        PIECE_PANNEAU,
        etat::{ErreurEtat, EtatMorceau, Evenement, Publication, Rupture},
        fiche::BORNES_SEUIL_RUPTURE_NS,
        fixture::{SEUIL_VITRINE_NS, facade},
        obstacles::publier,
        reseau::{Diffusion, IdClient, Recepteur, Trames},
    };

    const DT: f32 = 1.0 / 30.0;
    const MASSE_KG: f32 = 1_400.0;
    const BATIMENT: Id = Id(0x0B00_0000_0000_0007);
    /// `Vehicule::avancer` donne l'identifiant 0 au véhicule.
    const VOITURE: u64 = 0;
    /// Capsule d'un piéton : 0,3 m de rayon, 1,8 m de haut.
    const RAYON_PIETON: f64 = 0.3;
    const AXES_MONDE: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn libre(_: Id) -> bool {
        false
    }

    /// Boîte alignée sur les axes du monde qui contient les triangles.
    fn englobante(triangles: &[[[f64; 3]; 3]]) -> Obb {
        let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in triangles.iter().flatten() {
            for ((bas, haut), x) in min.iter_mut().zip(&mut max).zip(p) {
                *bas = bas.min(*x);
                *haut = haut.max(*x);
            }
        }
        Obb {
            centre: std::array::from_fn(|k| 0.5 * (min[k] + max[k])),
            axes: AXES_MONDE,
            demi: std::array::from_fn(|k| 0.5 * (max[k] - min[k])),
        }
    }

    /// Façade d'essai lue par le lecteur des panneaux de `mcf_monde`, posée en `origine` sans rotation : panneaux
    /// du monde (gauche puis droit) et boîtes du cadre fixe.
    fn poser(origine: [f64; 3]) -> (Vec<PanneauCollision>, Vec<Obb>) {
        let (modele, avis) = lire_modele_panneaux_octets(&facade().glb(), &LimitesGlb::default()).unwrap();
        assert!(avis.is_empty(), "{avis:?}");
        let deplacer = |mut b: Obb| {
            for (c, o) in b.centre.iter_mut().zip(origine) {
                *c += o;
            }
            b
        };
        let panneaux = modele
            .panneaux
            .iter()
            .map(|p| {
                PanneauCollision::nouveau(
                    BATIMENT,
                    p.indice,
                    p.noeud.clone(),
                    deplacer(p.boite()),
                    p.seuil_rupture_ns,
                )
            })
            .collect();
        let pris: BTreeSet<usize> = modele
            .panneaux
            .iter()
            .flat_map(|p| p.cols.iter().copied())
            .collect();
        let cadre = modele
            .cols
            .iter()
            .enumerate()
            .filter(|(k, c)| !pris.contains(k) && !c.ouvrant)
            .map(|(_, c)| deplacer(englobante(&c.triangles)))
            .collect();
        (panneaux, cadre)
    }

    /// Façade : vitrines, obstacles, table, cadre, identifiants des panneaux gauche et droit.
    struct Banc {
        vitrines: Vitrines,
        obstacles: Obstacles,
        table: TableEtats,
        cadre: Vec<Obb>,
        gauche: Id,
        droit: Id,
    }

    fn banc(origine: [f64; 3]) -> Banc {
        let (panneaux, cadre) = poser(origine);
        let (mut vitrines, mut obstacles) = (Vitrines::new(), Obstacles::new());
        let avis = vitrines.ajouter_monde(&panneaux, &mut obstacles, libre);
        assert!(avis.is_empty(), "{avis:?}");
        assert_eq!((vitrines.len(), vitrines.murs(), obstacles.len()), (2, 0, 2));
        Banc {
            vitrines,
            obstacles,
            table: TableEtats::new(),
            cadre,
            gauche: id_panneau(BATIMENT, panneaux[0].indice_noeud),
            droit: id_panneau(BATIMENT, panneaux[1].indice_noeud),
        }
    }

    /// Axe de la capsule d'un piéton debout en (`x`, `z`), les pieds au sol.
    fn pieton(x: f64, z: f64) -> ([f64; 3], [f64; 3]) {
        ([x, RAYON_PIETON, z], [x, 1.8 - RAYON_PIETON, z])
    }

    /// Un piéton marche de z = 1,5 m à z = −1,5 m à l'abscisse `x`, par pas de 5 cm. Rend le premier contact :
    /// z, et le panneau touché (`None` : le cadre). `None` : il passe.
    fn marcher(b: &Banc, x: f64) -> Option<(f64, Option<Id>)> {
        for k in 0..=60 {
            let z = 1.5 - 0.05 * f64::from(k);
            let (pied, tete) = pieton(x, z);
            if let Some((id, _)) = b.vitrines.capsule(&b.table, pied, tete, RAYON_PIETON) {
                return Some((z, Some(id)));
            }
            if b.cadre
                .iter()
                .any(|c| c.capsule(pied, tete, RAYON_PIETON).is_some())
            {
                return Some((z, None));
            }
        }
        None
    }

    /// Ouvre le panneau `id` dans la table, sans véhicule.
    fn ouvrir(b: &mut Banc, id: Id, tick: u64) {
        let p = b.vitrines.panneau(id).unwrap();
        let rupture = Rupture {
            tick,
            impulsion_ns: 2.0 * p.seuil_ns,
            cause: None,
            position: p.boite.centre,
            boite_avant: p.boite,
            boite_apres: None,
        };
        b.table.ouvrir_panneau(id, p.seuil_ns, &rupture).unwrap();
    }

    #[test]
    fn facade_d_essai_deux_panneaux_et_un_cadre() {
        let (panneaux, cadre) = poser([0.0; 3]);
        assert_eq!((panneaux.len(), cadre.len()), (2, 4));
        assert_eq!(panneaux[0].noeud, "VITRE_G");
        assert_eq!(panneaux[1].noeud, "VITRE_D");
        for (p, x) in panneaux.iter().zip([-1.0, 1.0]) {
            assert_eq!(p.seuil_rupture_ns, f64::from(SEUIL_VITRINE_NS));
            assert!((p.obb.centre[0] - x).abs() < 1e-6 && (p.obb.centre[1] - 1.1).abs() < 1e-6);
            let mut demi = p.obb.demi;
            demi.sort_by(f64::total_cmp);
            let attendu = [0.02, 0.8, 1.1];
            assert!(
                demi.iter().zip(attendu).all(|(d, a)| (d - a).abs() < 1e-6),
                "{:?}",
                p.obb
            );
        }
        // Les bornes du seuil sont celles de la fiche d'un objet cassable.
        assert_eq!(BORNES_SEUIL_NS, BORNES_SEUIL_RUPTURE_NS);
        // Le lecteur sans les panneaux garde les six maillages comme des murs.
        let sans = mcf_monde::glb::lire_modele_octets(&facade().glb(), &LimitesGlb::default()).unwrap();
        assert!(sans.panneaux.is_empty());
        assert_eq!(sans.cols.len(), 6);
    }

    #[test]
    fn identifiant_du_panneau() {
        // Valeurs de référence, calculées à part (FNV-1a 64 bits sur 16 octets, puis sur 24 octets).
        assert_eq!(id_panneau(Id(7), 3), Id(0x7c2b_1758_1cd0_d181));
        assert_eq!(id_panneau(Id(7), 4), Id(0x1710_fa85_537d_4426));
        assert_eq!(id_panneau(Id(8), 3), Id(0x1f0b_9503_0497_708e));
        assert_eq!(empreinte(Id(7), 3, 1), Id(0x9fe2_6752_a9fa_0180));
    }

    /// Critère de l'étape 8 : la capsule d'un piéton passe par le panneau ouvert ; elle est bloquée par le panneau
    /// intact et par le panneau voisin.
    #[test]
    fn pieton_passe_par_le_panneau_ouvert_seulement() {
        let mut b = banc([0.0; 3]);
        // Panneaux intacts : bloqué à gauche et à droite, au bord du rayon de la capsule.
        let (z, touche) = marcher(&b, -1.0).expect("bloqué par la vitrine gauche");
        assert_eq!(touche, Some(b.gauche));
        assert!((z - 0.3).abs() < 1e-9, "{z}");
        assert_eq!(marcher(&b, 1.0).map(|c| c.1), Some(Some(b.droit)));
        // Le cadre est un mur fixe : pilier du milieu.
        assert_eq!(marcher(&b, 0.0).map(|c| c.1), Some(None));
        let mut solides = Vec::new();
        let zone = Obb {
            centre: [0.0, 1.0, 0.0],
            axes: AXES_MONDE,
            demi: [3.0, 1.0, 1.0],
        };
        b.vitrines.panneaux_solides_dans(&b.table, &zone, &mut solides);
        assert_eq!(solides.len(), 2);
        // Les véhicules voient les deux panneaux par `obstacles`, sous les mêmes identifiants.
        assert!(b.obstacles.contient(b.gauche) && b.obstacles.contient(b.droit));
        assert_eq!(
            b.obstacles.boite_intacte(b.gauche),
            b.vitrines.panneau(b.gauche).map(|p| &p.boite)
        );

        // Vitrine gauche ouverte : le piéton passe à gauche, sans toucher le cadre.
        let gauche = b.gauche;
        ouvrir(&mut b, gauche, 5);
        assert!(!b.vitrines.solide(b.gauche, &b.table) && b.vitrines.solide(b.droit, &b.table));
        assert_eq!(marcher(&b, -1.0), None);
        // Le panneau voisin et le cadre bloquent toujours.
        assert_eq!(marcher(&b, 1.0).map(|c| c.1), Some(Some(b.droit)));
        assert_eq!(marcher(&b, 0.0).map(|c| c.1), Some(None));
        solides.clear();
        b.vitrines.panneaux_solides_dans(&b.table, &zone, &mut solides);
        assert_eq!(solides.iter().map(|s| s.0).collect::<Vec<_>>(), [b.droit]);
        // La ligne du panneau : une pièce, retirée.
        let ligne = b.table.ligne(b.gauche).unwrap();
        assert_eq!(
            ligne.morceaux,
            BTreeMap::from([(PIECE_PANNEAU, EtatMorceau::Retire)])
        );
        assert!(ligne.boite_cassee.is_none() && !ligne.lumiere);

        // Remise : refusée tant qu'un piéton est dans l'ouverture (contrôle de recouvrement de l'étape 3).
        let (pied, tete) = pieton(-1.0, 0.0);
        let place = |_: Id, boite: &Obb| boite.capsule(pied, tete, RAYON_PIETON).is_none();
        assert_eq!(
            b.table.remettre(b.gauche, 9, place),
            Err(ErreurEtat::PlaceOccupee)
        );
        assert_eq!(marcher(&b, -1.0), None);
        // Le piéton parti, la vitrine revient : elle bloque de nouveau.
        let (pied, tete) = pieton(-1.0, 3.0);
        let place = |_: Id, boite: &Obb| boite.capsule(pied, tete, RAYON_PIETON).is_none();
        b.table.remettre(b.gauche, 10, place).unwrap();
        assert_eq!(marcher(&b, -1.0).map(|c| c.1), Some(Some(b.gauche)));
        // Capsule non valide : aucun contact, aucune panique.
        let (pied, tete) = pieton(-1.0, 0.0);
        assert!(b.vitrines.capsule(&b.table, pied, tete, f64::NAN).is_none());
        assert!(
            b.vitrines
                .capsule(&b.table, [f64::NAN; 3], tete, RAYON_PIETON)
                .is_none()
        );
    }

    /// Berline de référence ramenée à 1 400 kg, à l'origine, lancée à `vitesse` m/s vers −Z.
    fn vehicule(vitesse: f32) -> Vehicule {
        let mut fiche = FicheVehicule::lire(BERLINE.as_bytes()).unwrap();
        fiche.masse_kg = MASSE_KG;
        let mut v = Vehicule::nouveau(Arc::new(fiche), Vec3::ZERO, Quat::IDENTITY);
        v.vitesse = v.avant() * vitesse;
        v
    }

    /// Avant de la caisse sur l'axe Z (avant = −Z : le plus petit z des coins).
    fn avant_z(v: &Vehicule) -> f32 {
        v.boite_caisse()
            .coins()
            .iter()
            .map(|c| c.z)
            .fold(f32::MAX, f32::min)
    }

    /// Une berline devant un panneau de vitrine seul, sur un sol plan.
    struct Scene {
        vitrines: Vitrines,
        obstacles: Obstacles,
        table: TableEtats,
        v: Vehicule,
        decor: SolAvecBoites,
        tick: u64,
        panneau: Id,
        /// Face du panneau tournée vers la voiture (z).
        face_z: f32,
    }

    impl Scene {
        /// Berline à `vitesse` m/s. Un panneau de 1,6 × 2,2 × 0,04 m, de seuil `seuil_ns`, est devant elle : sa
        /// face est à `ecart` m de l'avant de la caisse.
        fn nouvelle(vitesse: f32, ecart: f32, seuil_ns: f64) -> Self {
            Self::avec_epaisseur(vitesse, ecart, seuil_ns, 0.04)
        }

        /// Comme [`Scene::nouvelle`], avec un panneau de `epaisseur` m.
        fn avec_epaisseur(vitesse: f32, ecart: f32, seuil_ns: f64, epaisseur: f64) -> Self {
            let v = vehicule(vitesse);
            let face_z = avant_z(&v) - ecart;
            let boite = Obb {
                centre: [0.0, 1.1, f64::from(face_z) - 0.5 * epaisseur],
                axes: AXES_MONDE,
                demi: [0.8, 1.1, 0.5 * epaisseur],
            };
            let (mut vitrines, mut obstacles) = (Vitrines::new(), Obstacles::new());
            let panneau = vitrines
                .ajouter(
                    &PanneauCollision::nouveau(BATIMENT, 5, "VITRE", boite, seuil_ns),
                    &mut obstacles,
                    libre,
                )
                .unwrap();
            Self {
                vitrines,
                obstacles,
                table: TableEtats::new(),
                v,
                decor: SolAvecBoites::default(),
                tick: 0,
                panneau,
                face_z,
            }
        }

        /// Un pas fixe du serveur : véhicules, ruptures, publication. Rend le nombre de ruptures.
        fn pas(&mut self) -> (u32, Publication) {
            let prefs = Preferences::default();
            {
                let sol = self.obstacles.sol(&self.decor, &self.table);
                self.v.avancer(DT, Commandes::default(), &prefs, &sol);
            }
            let ruptures = self
                .obstacles
                .apres_pas(self.tick, &[(VOITURE, &self.v)], &mut self.table);
            self.tick += 1;
            (ruptures, publier(&mut self.table))
        }

        /// Nombre de plans du panneau contre une boîte de 3 m de demi-côté autour de lui.
        fn plans(&self) -> usize {
            let sol = self.obstacles.sol(&self.decor, &self.table);
            let boite = Boite {
                centre: Vec3::new(0.0, 1.0, self.face_z),
                rotation: Quat::IDENTITY,
                demi: Vec3::splat(3.0),
            };
            let mut plans = Vec::new();
            sol.plans_contre_boite(&boite, &mut plans);
            plans.iter().filter(|p| p.id == self.panneau.0).count()
        }

        /// Impulsion maximale du panneau pour la voiture, avant un pas.
        fn maximum(&self) -> f32 {
            self.obstacles
                .sol(&self.decor, &self.table)
                .impulsion_max_vehicule_ns(self.panneau.0, VOITURE)
        }
    }

    /// Critère de l'étape 8 : voiture de 1 400 kg au-dessus du seuil. Le panneau s'ouvre au même pas, la voiture
    /// garde sa vitesse moins « seuil / masse ».
    #[test]
    fn voiture_au_dessus_du_seuil_le_panneau_s_ouvre() {
        let v0 = 30.0 / 3.6;
        let mut s = Scene::nouvelle(v0, 1.0, f64::from(SEUIL_VITRINE_NS));
        assert_eq!(s.plans(), 1);
        assert_eq!(s.maximum(), SEUIL_VITRINE_NS);
        let mut ouvert = None;
        // Vitesse avant le premier pas de choc : sans commande, le frein moteur ralentit déjà la voiture.
        let mut avant_choc = None;
        for pas in 0..30_u64 {
            let avant = s.v.vitesse.length();
            let (n, publication) = s.pas();
            if s.v.choc.is_some() {
                avant_choc.get_or_insert(avant);
            }
            if n == 0 {
                assert!(publication.is_empty(), "{publication:?}");
                continue;
            }
            assert!(ouvert.is_none(), "une seule rupture");
            assert_eq!(n, 1);
            // État et collision changent au même pas fixe : une ligne, la pièce retirée, plus aucun plan.
            assert!(!s.vitrines.solide(s.panneau, &s.table));
            assert_eq!(publication.modifies, vec![s.panneau]);
            let ligne = s.table.ligne(s.panneau).unwrap();
            assert_eq!(
                ligne.morceaux,
                BTreeMap::from([(PIECE_PANNEAU, EtatMorceau::Retire)])
            );
            assert_eq!((ligne.revision, ligne.tick_rupture), (1, pas));
            match publication.evenements.as_slice() {
                [
                    Evenement::ObjetCasse { id, impulsion_ns, .. },
                    Evenement::CollisionChangee {
                        boite_avant,
                        boite_apres,
                        ..
                    },
                ] => {
                    assert_eq!(*id, s.panneau);
                    assert!(*impulsion_ns >= SEUIL_VITRINE_NS, "{impulsion_ns}");
                    assert_eq!(
                        boite_avant.as_ref(),
                        Some(&s.vitrines.panneau(s.panneau).unwrap().boite)
                    );
                    assert!(boite_apres.is_none());
                }
                autres => panic!("événements de la rupture : {autres:?}"),
            }
            assert_eq!(s.plans(), 0);
            let apres = s.v.vitesse.length();
            let depart = avant_choc.expect("un choc avant la rupture");
            println!(
                "vitrine {SEUIL_VITRINE_NS} N·s, {MASSE_KG} kg à {:.2} km/h : ouverte au pas {pas}, vitesse avant le \
                 premier pas de choc {depart:.3} m/s, après la rupture {apres:.3} m/s ({:.2} km/h), perte de \
                 l'épisode {:.3} m/s (seuil / masse = {:.3})",
                v0 * 3.6,
                apres * 3.6,
                depart - apres,
                SEUIL_VITRINE_NS / MASSE_KG,
            );
            // La voiture ne s'arrête pas net : elle perd « seuil / masse », et un peu de frein moteur.
            let perte = depart - apres;
            assert!(
                perte > 0.8 * SEUIL_VITRINE_NS / MASSE_KG && perte < 1.6 * SEUIL_VITRINE_NS / MASSE_KG,
                "{perte}"
            );
            ouvert = Some(pas);
        }
        assert!(ouvert.is_some(), "la vitrine doit s'ouvrir");
        // La voiture a traversé le plan de la vitrine.
        assert!(avant_z(&s.v) < s.face_z - 1.0, "{} {}", avant_z(&s.v), s.face_z);
        assert_eq!(s.obstacles.anomalies(), 0);
    }

    /// Critère de l'étape 8 : voiture de 1 400 kg au-dessous du seuil. Le panneau est un mur.
    #[test]
    fn voiture_au_dessous_du_seuil_le_panneau_est_un_mur() {
        let v0 = 10.0 / 3.6;
        let seuil = 20_000.0;
        let mut s = Scene::nouvelle(v0, 0.5, seuil);
        let mut choc = false;
        for _ in 0..60 {
            let (n, _) = s.pas();
            assert_eq!(n, 0);
            choc |= s.v.choc.is_some();
        }
        assert!(choc, "la voiture doit toucher le panneau");
        assert!(s.vitrines.solide(s.panneau, &s.table) && s.table.is_empty());
        assert_eq!(s.plans(), 1);
        println!(
            "vitrine {seuil} N·s, {MASSE_KG} kg à {:.2} km/h : intacte, vitesse après 60 pas {:.3} m/s, avant de la \
             caisse à {:.3} m de la face (négatif : enfoncé)",
            v0 * 3.6,
            s.v.vitesse.length(),
            avant_z(&s.v) - s.face_z,
        );
        // La voiture n'a pas traversé : son avant reste devant la face du panneau, à la tolérance du contact près.
        assert!(avant_z(&s.v) > s.face_z - 0.1, "{} {}", avant_z(&s.v), s.face_z);

        // Famille coupée : même à 30 km/h contre 800 N·s, le panneau est un mur.
        let mut s = Scene::nouvelle(30.0 / 3.6, 1.0, f64::from(SEUIL_VITRINE_NS));
        s.obstacles.reglages.panneaux = false;
        assert_eq!(s.maximum(), f32::INFINITY);
        for _ in 0..30 {
            assert_eq!(s.pas().0, 0);
        }
        println!(
            "famille coupée, {MASSE_KG} kg à 30 km/h contre {SEUIL_VITRINE_NS} N·s : intacte, avant de la caisse à \
             {:.3} m de la face (négatif : enfoncé)",
            avant_z(&s.v) - s.face_z,
        );
        assert!(s.table.is_empty());
        assert!(avant_z(&s.v) > s.face_z - 0.3, "{} {}", avant_z(&s.v), s.face_z);
    }

    /// Décision de Boss après l'étape 8 : une voiture de 1 400 kg à 120 km/h ne traverse pas un panneau intact de
    /// 0,02 m d'épaisseur ([`EPAISSEUR_PANNEAU_MIN_M`] : la vitre plane d'un modèle), avec le pas fixe de 1/30 s
    /// et les sous-pas du moteur. Le seuil est le plafond de la fiche : le panneau ne cède pas. Douze écarts de
    /// départ : la voiture fait 1,11 m par pas fixe, le pas du choc tombe donc à douze distances de la face.
    #[test]
    fn voiture_a_120_km_h_ne_traverse_pas_un_panneau_mince() {
        let v0 = 120.0 / 3.6;
        let seuil = BORNES_SEUIL_NS.1;
        let mut pire = f32::MIN;
        for k in 0..12_u8 {
            let ecart = 0.5 + 0.1 * f32::from(k);
            let mut s = Scene::avec_epaisseur(v0, ecart, seuil, EPAISSEUR_PANNEAU_MIN_M);
            // Enfoncement : distance de l'avant de la caisse derrière la face du panneau (m). Négatif : devant.
            let (mut enfonce, mut pas_du_pire, mut premier_choc, mut impulsion) =
                (f32::MIN, 0, None, 0.0_f32);
            for pas in 0..60_u32 {
                let (n, publication) = s.pas();
                assert_eq!(n, 0, "écart {ecart} m, pas {pas} : le panneau ne doit pas céder");
                assert!(publication.is_empty(), "{publication:?}");
                if let Some(choc) = &s.v.choc {
                    premier_choc.get_or_insert(pas);
                    impulsion = impulsion.max(choc.impulsion_ns);
                }
                let e = s.face_z - avant_z(&s.v);
                if e > enfonce {
                    (enfonce, pas_du_pire) = (e, pas);
                }
            }
            let fin = s.face_z - avant_z(&s.v);
            println!(
                "panneau de {EPAISSEUR_PANNEAU_MIN_M} m, {seuil} N·s, {MASSE_KG} kg à {:.1} km/h, écart de départ \
                 {ecart:.1} m : premier choc au pas {premier_choc:?}, plus grande impulsion d'un pas {impulsion:.0} \
                 N·s, enfoncement maximal {enfonce:.4} m (pas {pas_du_pire}), enfoncement après 60 pas {fin:.4} m, \
                 vitesse après 60 pas {:.3} m/s",
                v0 * 3.6,
                s.v.vitesse.length(),
            );
            assert!(
                premier_choc.is_some(),
                "écart {ecart} m : la voiture doit toucher le panneau"
            );
            // Le panneau est resté un mur : aucune ligne, un plan, aucune anomalie.
            assert!(s.vitrines.solide(s.panneau, &s.table) && s.table.is_empty());
            assert_eq!(s.plans(), 1);
            assert_eq!(s.obstacles.anomalies(), 0);
            // La voiture n'a pas traversé : son avant n'est jamais passé derrière le dos du panneau.
            assert!(
                enfonce < EPAISSEUR_PANNEAU_MIN_M as f32,
                "écart {ecart} m : enfoncement {enfonce} m"
            );
            pire = pire.max(enfonce);
        }
        println!(
            "panneau de {EPAISSEUR_PANNEAU_MIN_M} m à 120 km/h, 12 écarts : enfoncement maximal {pire:.4} m"
        );
    }

    /// Règle de sécurité : un panneau refusé reste un mur, pour les piétons et pour les véhicules.
    #[test]
    fn panneau_refuse_reste_un_mur() {
        let (panneaux, _) = poser([0.0; 3]);
        let gauche = id_panneau(BATIMENT, panneaux[0].indice_noeud);
        let (mut vitrines, mut obstacles) = (Vitrines::new(), Obstacles::new());
        let table = TableEtats::new();
        // L'empreinte du panneau gauche est déjà un identifiant de la carte.
        let avis = vitrines.ajouter_monde(&panneaux, &mut obstacles, |id| id == gauche);
        assert_eq!(avis.len(), 1, "{avis:?}");
        assert!(
            avis[0].contains("VITRE_G") && avis[0].contains("déjà pris"),
            "{}",
            avis[0]
        );
        assert_eq!((vitrines.len(), vitrines.murs(), obstacles.len()), (2, 1, 2));
        // Il n'est pas connu sous cette empreinte : la table ne peut pas l'ouvrir. Il est un mur sous un autre plan.
        assert!(vitrines.panneau(gauche).is_none() && !obstacles.contient(gauche));
        let mur = vitrines.panneaux().find(|p| p.mur).unwrap().clone();
        assert_eq!(
            (mur.batiment, mur.indice_noeud),
            (BATIMENT, panneaux[0].indice_noeud)
        );
        assert!(obstacles.contient(mur.id) && vitrines.solide(mur.id, &table));
        let decor = SolAvecBoites::default();
        assert_eq!(
            obstacles
                .sol(&decor, &table)
                .impulsion_max_vehicule_ns(mur.id.0, VOITURE),
            f32::INFINITY
        );
        // Le piéton est bloqué par ce mur.
        let (pied, tete) = pieton(-1.0, 0.1);
        assert_eq!(
            vitrines.capsule(&table, pied, tete, RAYON_PIETON).map(|c| c.0),
            Some(mur.id)
        );
        // Un panneau ne se retire pas des obstacles : son retrait ferait un trou pour les véhicules.
        assert!(!obstacles.retirer(mur.id) && obstacles.contient(mur.id));

        // Le même panneau donné deux fois : le second est un mur aussi.
        let erreur = vitrines.ajouter(&panneaux[1], &mut obstacles, libre);
        assert_eq!(
            erreur,
            Err(ErreurVitrine::IdPris(id_panneau(
                BATIMENT,
                panneaux[1].indice_noeud
            )))
        );
        assert_eq!((vitrines.len(), vitrines.murs()), (3, 2));
        // Seuil hors bornes : mur.
        let mut faux = panneaux[1].clone();
        faux.indice_noeud = 99;
        faux.seuil_rupture_ns = 50.0;
        assert_eq!(
            vitrines.ajouter(&faux, &mut obstacles, libre),
            Err(ErreurVitrine::Seuil(50.0))
        );
        faux.indice_noeud = 98;
        faux.seuil_rupture_ns = f64::NAN;
        assert!(matches!(
            vitrines.ajouter(&faux, &mut obstacles, libre),
            Err(ErreurVitrine::Seuil(_))
        ));
        assert_eq!((vitrines.len(), vitrines.murs(), obstacles.len()), (5, 4, 5));
        // Boîte non finie ou de côté nul : rien n'est posé (un monde ne donne jamais ce panneau).
        let mut faux = panneaux[1].clone();
        faux.indice_noeud = 97;
        faux.obb.centre[0] = f64::INFINITY;
        assert_eq!(
            vitrines.ajouter(&faux, &mut obstacles, libre),
            Err(ErreurVitrine::Boite)
        );
        faux.obb.centre[0] = 0.0;
        faux.obb.demi[0] = 0.0;
        assert_eq!(
            vitrines.ajouter(&faux, &mut obstacles, libre),
            Err(ErreurVitrine::Boite)
        );
        assert_eq!((vitrines.len(), obstacles.len()), (5, 5));
    }

    /// Un pas du serveur pour le réseau : publication de la table, diffusion, lecture des trames par les clients.
    /// `octets` : octets envoyés à chaque client (fiable, poses, effets).
    fn diffuser(
        tick: u64,
        table: &mut TableEtats,
        diffusion: &mut Diffusion,
        clients: &mut [(u64, &mut Recepteur)],
        octets: &mut BTreeMap<u64, [usize; 3]>,
    ) {
        let publication = table.publier();
        diffusion.apres_pas(tick, &publication, table, std::iter::empty());
        let mut trames = Trames::default();
        for (client, recepteur) in clients.iter_mut() {
            diffusion.trames(IdClient(*client), table, &mut trames).unwrap();
            let compte = octets.entry(*client).or_default();
            for (i, trame) in [&trames.fiable, &trames.poses, &trames.effets]
                .into_iter()
                .enumerate()
            {
                compte[i] += trame.len();
                if !trame.is_empty() {
                    recepteur.recevoir(trame).unwrap();
                }
            }
        }
    }

    /// Critère de l'étape 8 : 2 clients et un joueur tardif, par le module `reseau` sans changement. Octets
    /// mesurés.
    #[test]
    fn reseau_deux_clients_et_joueur_tardif() {
        let mut b = banc([20.0, 0.0, 20.0]);
        let (gauche, droit) = (b.gauche, b.droit);
        let mut diffusion = Diffusion::new();
        let (mut proche, mut autre, mut loin, mut tardif) = (
            Recepteur::new(),
            Recepteur::new(),
            Recepteur::new(),
            Recepteur::new(),
        );
        for (client, x) in [(1, 10.0), (2, 150.0), (3, 610.0)] {
            diffusion.ajouter_client(IdClient(client)).unwrap();
            diffusion.placer_client(IdClient(client), [x, 0.0, 10.0]).unwrap();
        }
        let mut octets: BTreeMap<u64, [usize; 3]> = BTreeMap::new();
        // Ticks 1 à 3 : zones annoncées, rien de cassé.
        for tick in 1..=3 {
            diffuser(
                tick,
                &mut b.table,
                &mut diffusion,
                &mut [(1, &mut proche), (2, &mut autre), (3, &mut loin)],
                &mut octets,
            );
        }
        assert!(proche.is_empty() && autre.is_empty() && loin.is_empty());
        let depart = octets.clone();
        // Tick 4 : la vitrine gauche s'ouvre. Les clients proches ont l'état au même tick.
        ouvrir(&mut b, gauche, 4);
        let version = b.table.version(gauche);
        diffuser(
            4,
            &mut b.table,
            &mut diffusion,
            &mut [(1, &mut proche), (2, &mut autre), (3, &mut loin)],
            &mut octets,
        );
        // Les deux clients proches ont l'état complet : une pièce, retirée. Aucune pose.
        for r in [&proche, &autre] {
            let ligne = r.ligne(gauche).expect("état reçu au tick de la rupture");
            assert_eq!(ligne.version(), Some(version));
            assert!(ligne.retire);
            assert_eq!(
                ligne.morceaux,
                BTreeMap::from([(PIECE_PANNEAU, EtatMorceau::Retire)])
            );
            assert_eq!(r.pose(gauche, PIECE_PANNEAU), None);
            assert_eq!(r.etat(droit), EtatObjet::Intact);
        }
        let de = |octets: &BTreeMap<u64, [usize; 3]>, client: u64, k: usize| {
            octets[&client][k] - depart.get(&client).map_or(0, |d| d[k])
        };
        println!(
            "vitrine ouverte, tick de la rupture : client proche {} octets fiables, {} octets de poses, {} octets \
             d'effets ; client à 600 m {} octets fiables, {} octets d'effets",
            de(&octets, 1, 0),
            de(&octets, 1, 1),
            de(&octets, 1, 2),
            de(&octets, 3, 0),
            de(&octets, 3, 2),
        );
        assert_eq!(de(&octets, 1, 0), de(&octets, 2, 0));
        assert_eq!((de(&octets, 1, 1), de(&octets, 3, 1)), (0, 0));
        // Le client à 600 m a le résumé : « retiré », sans le détail. Il arrive en 30 ticks au plus.
        let mut tick = 4;
        while loin.ligne(gauche).is_none() && tick < 34 {
            tick += 1;
            diffuser(
                tick,
                &mut b.table,
                &mut diffusion,
                &mut [(1, &mut proche), (2, &mut autre), (3, &mut loin)],
                &mut octets,
            );
        }
        let resume = loin.ligne(gauche).expect("résumé reçu");
        assert!(resume.retire && resume.revision.is_none() && resume.morceaux.is_empty());
        println!(
            "client à 600 m : résumé reçu au tick {tick} (rupture au tick 4), {} octets fiables depuis la rupture",
            de(&octets, 3, 0)
        );

        // Joueur tardif : il arrive 100 ticks après la rupture, près de la vitrine.
        diffusion.ajouter_client(IdClient(4)).unwrap();
        diffusion.placer_client(IdClient(4), [10.0, 0.0, 10.0]).unwrap();
        let mut tick = 104;
        diffuser(
            tick,
            &mut b.table,
            &mut diffusion,
            &mut [(4, &mut tardif)],
            &mut octets,
        );
        let premier = octets[&4][0];
        while tardif.ligne(gauche).is_none() && tick < 134 {
            tick += 1;
            diffuser(
                tick,
                &mut b.table,
                &mut diffusion,
                &mut [(4, &mut tardif)],
                &mut octets,
            );
        }
        let ligne = tardif.ligne(gauche).expect("état reçu par le joueur tardif");
        assert_eq!(ligne.version(), Some(version));
        assert_eq!(
            ligne.morceaux,
            BTreeMap::from([(PIECE_PANNEAU, EtatMorceau::Retire)])
        );
        println!(
            "joueur tardif : état reçu au tick {tick} (arrivée au tick 104), {premier} octets fiables au premier \
             tick, {} octets fiables en tout",
            octets[&4][0]
        );

        // Remise : tous les clients reviennent à l'état de la carte.
        b.table.remettre(gauche, tick + 1, |_, _| true).unwrap();
        for k in 1..=30 {
            diffuser(
                tick + k,
                &mut b.table,
                &mut diffusion,
                &mut [
                    (1, &mut proche),
                    (2, &mut autre),
                    (3, &mut loin),
                    (4, &mut tardif),
                ],
                &mut octets,
            );
        }
        for r in [&proche, &autre, &loin, &tardif] {
            assert_eq!(r.etat(gauche), EtatObjet::Intact);
        }
        assert!(b.vitrines.solide(gauche, &b.table));
    }
}

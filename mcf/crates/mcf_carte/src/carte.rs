//! Le document de carte : sources, historique (annuler / refaire illimité dans une limite mémoire) et dérivés
//! recalculés à la demande. Toute modification passe par une **transaction** : elle est validée en entier ou
//! annulée en entier (invariant 5 de `ARCHITECTURE_DONNEES_CARTE.md`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use mcf_geo::{ClasseRoute, P2, polygone};

use crate::batiments::{Batiment, Origine, Transformation};
use crate::contours::{Contour, Contours, UsageContour};
use crate::decor::ObjetDecor;
use crate::fondations::{self, Assise, CouloirRampe};
use crate::gabarits::{Densite, Famille};
use crate::geometrie::{self, GeoReseau};
use crate::ids::Id;
use crate::ilots::{self, Ilot};
use crate::lotissement;
use crate::manifeste::Manifeste;
use crate::paysage::{self, GeoGrotte, Paysage, ProfilRiviere, Riviere};
use crate::peinture::{Bloc, Peinture, Surface};
use crate::quartiers::{Affectation, Quartiers, ZoneLibre};
use crate::references::{self, ImageRgba, Reference, References};
use crate::releve;
use crate::relief::{self, AltitudesReseau, Pinceau, Relief, Zone};
use crate::reseau::Reseau;
use mcf_vegetation::VegetationCarte;

/// Côté des blocs de relief mémorisés pour l'annulation (échantillons).
const BLOC: usize = 32;
/// Étapes d'historique conservées.
pub const HISTORIQUE_MAX: usize = 300;
/// Budget de mémoire de l'historique (passé et futur) pour les données dont la taille est connue exactement : blocs
/// de relief, blocs de peinture du sol, pixels des calques de référence. Au-delà, les étapes les plus anciennes sont
/// oubliées (la dernière reste toujours annulable). Sans ce budget, 300 gestes de pinceau sur de grandes zones
/// gardaient plusieurs Gio en mémoire.
pub const HISTORIQUE_OCTETS_MAX: usize = 1 << 30;

/// Poids de l'historique d'annulation, pour le journal de l'éditeur.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BilanHistorique {
    /// Étapes annulables.
    pub passe: usize,
    /// Étapes à refaire.
    pub futur: usize,
    /// Octets mesurés (relief, peinture du sol, pixels des calques ; voir [`HISTORIQUE_OCTETS_MAX`]).
    pub octets: usize,
    /// Étapes qui gardent une copie entière du réseau routier.
    pub copies_reseau: usize,
    /// Étapes qui gardent une copie entière de la végétation.
    pub copies_vegetation: usize,
    /// Étapes qui gardent une copie entière du manifeste.
    pub copies_manifeste: usize,
    /// Calques d'objets copiés, toutes étapes confondues.
    pub copies_calques: usize,
}

/// Image « avant » d'une étape : ce qu'il faut remettre pour l'annuler.
#[derive(Debug, Clone, Default)]
struct Etape {
    libelle: String,
    manifeste: Option<Manifeste>,
    reseau: Option<Reseau>,
    quartiers: Option<Quartiers>,
    contours: Option<Contours>,
    references: Option<References>,
    paysage: Option<Paysage>,
    vegetation: Option<VegetationCarte>,
    batiments: BTreeMap<Id, Option<Batiment>>,
    decor: BTreeMap<Id, Option<ObjetDecor>>,
    relief: BTreeMap<(usize, usize), Vec<f32>>,
    calques: BTreeMap<String, Option<mcf_map::McfMap>>,
    /// Pixels des calques de référence peints (image « avant »).
    images: BTreeMap<Id, ImageRgba>,
    /// Blocs de peinture du sol (image « avant », `None` : bloc absent).
    peinture: BTreeMap<(usize, usize), Option<Bloc>>,
}

impl Etape {
    /// Octets des données dont la taille est connue exactement (voir [`HISTORIQUE_OCTETS_MAX`]). Les pixels d'un
    /// calque sont comptés même s'ils sont partagés avec la carte : borne haute.
    fn octets(&self) -> usize {
        let relief: usize = self.relief.values().map(|v| v.len() * size_of::<f32>()).sum();
        let peinture: usize = self.peinture.values().flatten().map(|b| b.octets()).sum();
        let images: usize = self.images.values().map(|i| i.rgba.len()).sum();
        relief + peinture + images
    }

    fn vide(&self) -> bool {
        self.peinture.is_empty() && self.vide_hors_peinture()
    }

    fn vide_hors_peinture(&self) -> bool {
        self.manifeste.is_none()
            && self.reseau.is_none()
            && self.quartiers.is_none()
            && self.contours.is_none()
            && self.references.is_none()
            && self.paysage.is_none()
            && self.vegetation.is_none()
            && self.batiments.is_empty()
            && self.decor.is_empty()
            && self.relief.is_empty()
            && self.calques.is_empty()
            && self.images.is_empty()
    }
}

/// Ce qui a changé depuis le dernier enregistrement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sale {
    /// Manifeste.
    pub manifeste: bool,
    /// Réseau.
    pub reseau: bool,
    /// Quartiers.
    pub quartiers: bool,
    /// Contours nommés.
    pub contours: bool,
    /// Calques de référence (fichier et images).
    pub references: bool,
    /// Paysage (marqueurs, rivières, grottes).
    pub paysage: bool,
    /// Végétation (`vegetation.json`).
    pub vegetation: bool,
    /// Cellules de bâti.
    pub batiments: bool,
    /// Cellules de décor.
    pub decor: bool,
    /// Tuiles de relief `(x, z)`.
    pub relief: BTreeSet<(usize, usize)>,
    /// Calques d'objets.
    pub calques: BTreeSet<String>,
    /// Images de calques de référence peintes (à réécrire).
    pub images: BTreeSet<Id>,
    /// Blocs de peinture du sol `(x, z)` (à réécrire ou supprimer).
    pub peinture: BTreeSet<(usize, usize)>,
}

impl Sale {
    /// Rien à enregistrer ?
    pub fn propre(&self) -> bool {
        *self == Self::default()
    }
}

/// Compteurs de révision : l'éditeur ne reconstruit que ce qui a changé.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Revisions {
    /// Réseau.
    pub reseau: u64,
    /// Relief source.
    pub relief: u64,
    /// Quartiers.
    pub quartiers: u64,
    /// Contours nommés.
    pub contours: u64,
    /// Calques de référence.
    pub references: u64,
    /// Paysage (marqueurs, rivières, grottes).
    pub paysage: u64,
    /// Végétation.
    pub vegetation: u64,
    /// Bâti.
    pub batiments: u64,
    /// Décor.
    pub decor: u64,
    /// Calques d'objets.
    pub calques: u64,
    /// Manifeste.
    pub manifeste: u64,
    /// Peinture du sol (voir aussi [`Peinture::blocs_changes_depuis`]).
    pub peinture: u64,
}

/// Données dérivées.
#[derive(Debug, Clone, Default)]
pub struct Derive {
    /// Géométrie du réseau.
    pub geo: GeoReseau,
    /// Altitudes du réseau.
    pub altitudes: AltitudesReseau,
    /// Îlots.
    pub ilots: Vec<Ilot>,
    /// Terrain final (terrassé, lits des rivières creusés). Partagé (`Arc`) : un monde construit (`mcf_monde`)
    /// le garde sans copie ; une retouche suivante le recopie une fois si ce monde vit encore (copie à l'écriture).
    pub terrain: Arc<Relief>,
    /// Rivières (copie de la source) et profil de leur eau.
    pub rivieres: BTreeMap<Id, (Riviere, ProfilRiviere)>,
    /// Géométrie des grottes.
    pub grottes: BTreeMap<Id, GeoGrotte>,
    /// Assises des bâtiments avec fondation (altitude de la dalle sur le relief source). Leur déblai est creusé
    /// dans `terrain` ; le rendu et les collisions de ces bâtiments lisent `y0` ici, pas le terrain.
    pub assises: BTreeMap<Id, Assise>,
    /// Couloirs des rampes côté amont creusés dans `terrain` (F4 b) : ceux donnés par [`Carte::fixer_couloirs`] et
    /// retenus par [`fondations::couloirs_retenus`]. Le rendu et les collisions des rampes amont les lisent ici.
    pub couloirs: BTreeMap<Id, Vec<CouloirRampe>>,
    /// Version des couloirs donnés ayant servi ([`Carte::fixer_couloirs`]).
    pub version_couloirs: u64,
    /// Révisions des sources ayant servi.
    pub revisions: Revisions,
    /// Dernière mise à jour du terrain final (ce que l'affichage doit refaire).
    pub maj_terrain: MajTerrain,
}

/// Mise à jour du terrain final : il passe de la version `de` à la version `a`. `blocs` : blocs de terrain
/// ([`relief::BLOC_TERRAIN`]) refaits, `None` si tout a été refait. Un affichage resté à la version `de` ne refait
/// que ces blocs ; sinon il refait tout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MajTerrain {
    /// Version d'avant.
    pub de: u64,
    /// Version actuelle.
    pub a: u64,
    /// Blocs refaits (`None` : tout).
    pub blocs: Option<BTreeSet<(usize, usize)>>,
}

/// Un projet de carte ouvert.
#[derive(Debug, Clone)]
pub struct Carte {
    /// Dossier du projet (`None` tant qu'il n'est pas enregistré).
    pub dossier: Option<PathBuf>,
    /// Manifeste.
    pub manifeste: Manifeste,
    /// Réseau routier.
    pub reseau: Reseau,
    /// Quartiers.
    pub quartiers: Quartiers,
    /// Contours nommés (entrées de souterrain…).
    pub contours: Contours,
    /// Calques de référence (placement ; les pixels sont dans `images_references`).
    pub references: References,
    /// Marqueurs, rivières et grottes.
    pub paysage: Paysage,
    /// Végétation : préréglages, zones, pinceaux de densité (E-23). Jamais la liste des plantes.
    pub vegetation: VegetationCarte,
    /// Pixels des calques de référence, par identifiant. Annuler un import retire seulement le calque (l'image reste
    /// en mémoire pour « refaire ») ; les coups de pinceau sur un calque (`peindre_reference`) sont dans l'historique.
    pub images_references: BTreeMap<Id, ImageRgba>,
    /// Calques de `references.json` dont l'image manque sur le disque (les images de calques restent hors git) :
    /// ignorés à l'ouverture avec un avertissement, mais réécrits tels quels dans `references.json` à
    /// l'enregistrement (le calage n'est pas perdu quand l'image revient).
    pub references_absentes: BTreeMap<Id, crate::references::Reference>,
    /// Version des pixels de chaque calque peint (l'éditeur ne renvoie au GPU que les images qui ont changé).
    pub versions_images: BTreeMap<Id, u64>,
    /// Bâti.
    pub batiments: BTreeMap<Id, Batiment>,
    /// Décor posé depuis la bibliothèque.
    pub decor: BTreeMap<Id, ObjetDecor>,
    /// Relief source.
    pub relief: Relief,
    /// Peinture du sol (revêtements drapés sur le terrain).
    pub peinture: Peinture,
    /// Calques d'objets posés (`.mcfmap`), par nom de fichier.
    pub calques: BTreeMap<String, mcf_map::McfMap>,
    /// Modifications non enregistrées.
    pub sale: Sale,
    /// Révisions courantes.
    pub revisions: Revisions,
    passe: Vec<Etape>,
    futur: Vec<Etape>,
    trait_en_cours: Option<Etape>,
    derive: Option<Derive>,
    /// Échantillons du relief source modifiés depuis le dernier calcul des dérivés.
    relief_touche: Option<Zone>,
    /// Dernière version du terrain final (croît à chaque mise à jour, jamais remise à zéro).
    version_terrain: u64,
    /// Mises à jour récentes du terrain final, des plus anciennes aux plus récentes.
    historique_terrain: std::collections::VecDeque<MajTerrain>,
    /// Couloirs des rampes côté amont donnés par l'appelant ([`Carte::fixer_couloirs`]). Dérivés : jamais
    /// enregistrés, hors de l'historique.
    couloirs: BTreeMap<Id, Vec<CouloirRampe>>,
    /// Croît à chaque changement de `couloirs`.
    version_couloirs: u64,
}

/// Mises à jour du terrain gardées pour un affichage qui en a sauté (pinceau ralenti, image lente).
const HISTORIQUE_TERRAIN: usize = 256;

/// Accès aux sources pendant une transaction ; chaque accès mémorise l'état d'avant.
pub struct Transaction<'a> {
    carte: &'a mut Carte,
    etape: Etape,
}

impl Transaction<'_> {
    /// Manifeste (lecture).
    pub fn manifeste(&self) -> &Manifeste {
        &self.carte.manifeste
    }

    /// Manifeste modifiable.
    pub fn manifeste_mut(&mut self) -> &mut Manifeste {
        if self.etape.manifeste.is_none() {
            self.etape.manifeste = Some(self.carte.manifeste.clone());
        }
        &mut self.carte.manifeste
    }

    /// Réseau modifiable.
    pub fn reseau(&mut self) -> &mut Reseau {
        if self.etape.reseau.is_none() {
            self.etape.reseau = Some(self.carte.reseau.clone());
        }
        &mut self.carte.reseau
    }

    /// Réseau et manifeste ensemble (le tracé a besoin des bornes).
    pub fn reseau_et_manifeste(&mut self) -> (&mut Reseau, &Manifeste) {
        if self.etape.reseau.is_none() {
            self.etape.reseau = Some(self.carte.reseau.clone());
        }
        (&mut self.carte.reseau, &self.carte.manifeste)
    }

    /// Quartiers modifiables.
    pub fn quartiers(&mut self) -> &mut Quartiers {
        if self.etape.quartiers.is_none() {
            self.etape.quartiers = Some(self.carte.quartiers.clone());
        }
        &mut self.carte.quartiers
    }

    /// Contours modifiables.
    pub fn contours(&mut self) -> &mut Contours {
        if self.etape.contours.is_none() {
            self.etape.contours = Some(self.carte.contours.clone());
        }
        &mut self.carte.contours
    }

    /// Paysage modifiable (marqueurs, rivières, grottes).
    pub fn paysage(&mut self) -> &mut Paysage {
        if self.etape.paysage.is_none() {
            self.etape.paysage = Some(self.carte.paysage.clone());
        }
        &mut self.carte.paysage
    }

    /// Végétation modifiable (préréglages, zones, pinceaux).
    pub fn vegetation(&mut self) -> &mut VegetationCarte {
        if self.etape.vegetation.is_none() {
            self.etape.vegetation = Some(self.carte.vegetation.clone());
        }
        &mut self.carte.vegetation
    }

    /// Calques de référence modifiables.
    pub fn references(&mut self) -> &mut References {
        if self.etape.references.is_none() {
            self.etape.references = Some(self.carte.references.clone());
        }
        &mut self.carte.references
    }

    fn noter_batiment(&mut self, id: Id) {
        self.etape
            .batiments
            .entry(id)
            .or_insert_with(|| self.carte.batiments.get(&id).cloned());
    }

    /// Bâtiment modifiable.
    pub fn batiment(&mut self, id: Id) -> Option<&mut Batiment> {
        self.noter_batiment(id);
        self.carte.batiments.get_mut(&id)
    }

    /// Ajoute ou remplace un bâtiment.
    pub fn poser_batiment(&mut self, id: Id, b: Batiment) {
        self.noter_batiment(id);
        self.carte.batiments.insert(id, b);
    }

    /// Retire un bâtiment.
    pub fn retirer_batiment(&mut self, id: Id) -> Option<Batiment> {
        self.noter_batiment(id);
        self.carte.batiments.remove(&id)
    }

    fn noter_objet(&mut self, id: Id) {
        self.etape
            .decor
            .entry(id)
            .or_insert_with(|| self.carte.decor.get(&id).cloned());
    }

    /// Objet de décor modifiable.
    pub fn objet(&mut self, id: Id) -> Option<&mut ObjetDecor> {
        self.noter_objet(id);
        self.carte.decor.get_mut(&id)
    }

    /// Ajoute ou remplace un objet de décor.
    pub fn poser_objet(&mut self, id: Id, o: ObjetDecor) {
        self.noter_objet(id);
        self.carte.decor.insert(id, o);
    }

    /// Retire un objet de décor.
    pub fn retirer_objet(&mut self, id: Id) -> Option<ObjetDecor> {
        self.noter_objet(id);
        self.carte.decor.remove(&id)
    }

    /// Calque d'objets modifiable.
    pub fn calque(&mut self, nom: &str) -> Option<&mut mcf_map::McfMap> {
        self.etape
            .calques
            .entry(nom.to_owned())
            .or_insert_with(|| self.carte.calques.get(nom).cloned());
        self.carte.calques.get_mut(nom)
    }

    /// Lecture de la carte pendant la transaction.
    pub fn carte(&self) -> &Carte {
        self.carte
    }
}

fn blocs_de(z: Zone) -> impl Iterator<Item = (usize, usize)> {
    let (bx0, bz0, bx1, bz1) = (z.x0 / BLOC, z.z0 / BLOC, z.x1.div_ceil(BLOC), z.z1.div_ceil(BLOC));
    (bz0..bz1).flat_map(move |bz| (bx0..bx1).map(move |bx| (bx, bz)))
}

impl Carte {
    /// Nouvelle carte vide (relief plat à 0 m), non encore enregistrée.
    pub fn nouvelle(manifeste: Manifeste) -> Result<Self, String> {
        manifeste.valider()?;
        // Plat à 0 m, ou au bord le plus proche si la plage d'altitude ne contient pas 0.
        let relief = Relief::plat(
            &manifeste,
            0.0f64.clamp(manifeste.altitude_min_m, manifeste.altitude_max_m),
        );
        let (tx, tz) = manifeste.tuiles();
        Ok(Self {
            dossier: None,
            relief,
            reseau: Reseau::default(),
            quartiers: Quartiers::default(),
            contours: Contours::default(),
            references: References::default(),
            paysage: Paysage::default(),
            vegetation: VegetationCarte::default(),
            images_references: BTreeMap::new(),
            versions_images: BTreeMap::new(),
            references_absentes: BTreeMap::new(),
            batiments: BTreeMap::new(),
            decor: BTreeMap::new(),
            calques: BTreeMap::new(),
            sale: Sale {
                manifeste: true,
                reseau: true,
                quartiers: true,
                contours: true,
                references: true,
                paysage: true,
                vegetation: true,
                batiments: true,
                decor: true,
                relief: (0..tz).flat_map(|z| (0..tx).map(move |x| (x, z))).collect(),
                calques: BTreeSet::new(),
                images: BTreeSet::new(),
                peinture: BTreeSet::new(),
            },
            revisions: Revisions::default(),
            peinture: Peinture::default(),
            manifeste,
            passe: Vec::new(),
            futur: Vec::new(),
            trait_en_cours: None,
            derive: None,
            relief_touche: None,
            version_terrain: 0,
            historique_terrain: std::collections::VecDeque::new(),
            couloirs: BTreeMap::new(),
            version_couloirs: 0,
        })
    }

    pub(crate) fn assembler(
        dossier: PathBuf,
        manifeste: Manifeste,
        reseau: Reseau,
        quartiers: Quartiers,
        contours: Contours,
        (references, images_references): (References, BTreeMap<Id, ImageRgba>),
        batiments: BTreeMap<Id, Batiment>,
        relief: Relief,
        calques: BTreeMap<String, mcf_map::McfMap>,
    ) -> Self {
        Self {
            dossier: Some(dossier),
            manifeste,
            reseau,
            quartiers,
            contours,
            references,
            paysage: Paysage::default(),
            vegetation: VegetationCarte::default(),
            images_references,
            versions_images: BTreeMap::new(),
            references_absentes: BTreeMap::new(),
            batiments,
            decor: BTreeMap::new(),
            relief,
            peinture: Peinture::default(),
            calques,
            sale: Sale::default(),
            revisions: Revisions::default(),
            passe: Vec::new(),
            futur: Vec::new(),
            trait_en_cours: None,
            derive: None,
            relief_touche: None,
            version_terrain: 0,
            historique_terrain: std::collections::VecDeque::new(),
            couloirs: BTreeMap::new(),
            version_couloirs: 0,
        }
    }

    /// Vérifie toutes les sources.
    pub fn valider(&self) -> Result<(), String> {
        self.manifeste.valider().map_err(|e| format!("manifeste : {e}"))?;
        self.reseau
            .valider(&self.manifeste)
            .map_err(|e| format!("réseau : {e}"))?;
        self.quartiers
            .valider(&self.manifeste)
            .map_err(|e| format!("quartiers : {e}"))?;
        self.contours
            .valider(&self.manifeste)
            .map_err(|e| format!("contours : {e}"))?;
        self.valider_references()?;
        self.paysage
            .valider(&self.manifeste)
            .map_err(|e| format!("paysage : {e}"))?;
        self.valider_vegetation()?;
        if self.batiments.len() > crate::batiments::MAX_BATIMENTS {
            return Err("trop de bâtiments".into());
        }
        for (id, b) in &self.batiments {
            b.valider(&self.manifeste)
                .map_err(|e| format!("bâtiment {id} : {e}"))?;
        }
        if self.decor.len() > crate::decor::MAX_OBJETS {
            return Err("trop d'objets de décor".into());
        }
        for (id, o) in &self.decor {
            o.valider(&self.manifeste)
                .map_err(|e| format!("objet de décor {id} : {e}"))?;
        }
        self.peinture
            .valider(&self.manifeste)
            .map_err(|e| format!("peinture du sol : {e}"))?;
        Ok(())
    }

    /// Exécute une modification. En cas d'erreur (ou de résultat invalide), tout est remis en l'état.
    pub fn modifier<R>(
        &mut self,
        libelle: &str,
        f: impl FnOnce(&mut Transaction<'_>) -> Result<R, String>,
    ) -> Result<R, String> {
        self.fin_trait();
        let mut tx = Transaction {
            carte: self,
            etape: Etape {
                libelle: libelle.to_owned(),
                ..Default::default()
            },
        };
        let resultat = f(&mut tx).and_then(|r| {
            let c = &tx.carte;
            let e = &tx.etape;
            if e.manifeste.is_some() {
                c.manifeste.valider().map_err(|m| format!("manifeste : {m}"))?;
            }
            if e.reseau.is_some() || e.manifeste.is_some() {
                c.reseau
                    .valider(&c.manifeste)
                    .map_err(|m| format!("réseau : {m}"))?;
            }
            if e.quartiers.is_some() {
                c.quartiers
                    .valider(&c.manifeste)
                    .map_err(|m| format!("quartiers : {m}"))?;
            }
            if e.contours.is_some() || e.manifeste.is_some() {
                c.contours
                    .valider(&c.manifeste)
                    .map_err(|m| format!("contours : {m}"))?;
            }
            if e.references.is_some() || e.manifeste.is_some() {
                c.valider_references()?;
            }
            if e.paysage.is_some() || e.manifeste.is_some() {
                c.paysage
                    .valider(&c.manifeste)
                    .map_err(|m| format!("paysage : {m}"))?;
            }
            if e.vegetation.is_some() || e.manifeste.is_some() {
                c.valider_vegetation()?;
            }
            for id in e.batiments.keys() {
                if let Some(b) = c.batiments.get(id) {
                    b.valider(&c.manifeste).map_err(|m| format!("bâtiment : {m}"))?;
                }
            }
            for id in e.decor.keys() {
                if let Some(o) = c.decor.get(id) {
                    o.valider(&c.manifeste).map_err(|m| format!("décor : {m}"))?;
                }
            }
            if c.decor.len() > crate::decor::MAX_OBJETS {
                return Err("trop d'objets de décor".into());
            }
            if e.manifeste.is_some() {
                c.peinture
                    .valider(&c.manifeste)
                    .map_err(|m| format!("peinture du sol : {m}"))?;
            }
            Ok(r)
        });
        let etape = tx.etape;
        match resultat {
            Ok(r) => {
                if !etape.vide() {
                    self.marquer(&etape);
                    self.empiler(etape);
                }
                Ok(r)
            }
            Err(e) => {
                self.restaurer(etape);
                Err(e)
            }
        }
    }

    /// Renomme la carte (E6 point 5) : seulement le champ `nom` du manifeste, le dossier ne change pas. Nom refusé
    /// s'il n'est pas un identifiant sûr ([`crate::manifeste::nom_sur`] : 1 à 64 caractères `a-z`, `0-9`, `_`, `-`,
    /// donc aucun chemin). Une étape d'historique ; aucune donnée dérivée n'est refaite (révision du manifeste
    /// inchangée : le nom n'entre dans aucun calcul). Rend `false` si le nom est déjà celui de la carte.
    pub fn renommer(&mut self, nom: &str) -> Result<bool, String> {
        if !crate::manifeste::nom_sur(nom) {
            return Err(
                "nom refusé : 1 à 64 caractères, minuscules, chiffres, « _ » et « - » seulement".into(),
            );
        }
        if nom == self.manifeste.nom {
            return Ok(false);
        }
        self.fin_trait();
        let etape = Etape {
            libelle: "Renommer la carte".into(),
            manifeste: Some(self.manifeste.clone()),
            ..Default::default()
        };
        self.manifeste.nom = nom.to_owned();
        self.sale.manifeste = true;
        self.empiler(etape);
        Ok(true)
    }

    /// Note les familles touchées par une étape.
    fn marquer(&mut self, e: &Etape) {
        if e.manifeste.is_some() {
            self.sale.manifeste = true;
            self.revisions.manifeste += 1;
        }
        if e.reseau.is_some() {
            self.sale.reseau = true;
            self.revisions.reseau += 1;
        }
        if e.quartiers.is_some() {
            self.sale.quartiers = true;
            self.revisions.quartiers += 1;
        }
        if e.contours.is_some() {
            self.sale.contours = true;
            self.revisions.contours += 1;
        }
        if e.references.is_some() {
            self.sale.references = true;
            self.revisions.references += 1;
        }
        if e.paysage.is_some() {
            self.sale.paysage = true;
            self.revisions.paysage += 1;
        }
        if e.vegetation.is_some() {
            self.sale.vegetation = true;
            self.revisions.vegetation += 1;
        }
        if !e.batiments.is_empty() {
            self.sale.batiments = true;
            self.revisions.batiments += 1;
        }
        if !e.decor.is_empty() {
            self.sale.decor = true;
            self.revisions.decor += 1;
        }
        if !e.relief.is_empty() {
            self.revisions.relief += 1;
            for (bx, bz) in e.relief.keys() {
                let z = self.zone_bloc(*bx, *bz);
                self.toucher_relief(z);
            }
            let par_tuile = (self.manifeste.tuile_m as f64 / self.manifeste.resolution_relief_m) as usize;
            for (bx, bz) in e.relief.keys() {
                let (x0, z0) = (bx * BLOC, bz * BLOC);
                let (x1, z1) = (x0 + BLOC, z0 + BLOC);
                // Les tuiles partagent leurs bords : un échantillon de bord appartient à deux tuiles.
                let (tx, tz) = self.manifeste.tuiles();
                for z in z0.saturating_sub(1) / par_tuile..=(z1 / par_tuile).min(tz - 1) {
                    for x in x0.saturating_sub(1) / par_tuile..=(x1 / par_tuile).min(tx - 1) {
                        self.sale.relief.insert((x, z));
                    }
                }
            }
        }
        if !e.calques.is_empty() {
            self.revisions.calques += 1;
            self.sale.calques.extend(e.calques.keys().cloned());
        }
        if !e.images.is_empty() {
            self.sale.references = true;
            self.revisions.references += 1;
            for id in e.images.keys() {
                self.sale.images.insert(*id);
                *self.versions_images.entry(*id).or_default() += 1;
            }
        }
        if !e.peinture.is_empty() {
            self.revisions.peinture += 1;
            self.sale.peinture.extend(e.peinture.keys().copied());
        }
    }

    /// Remet l'image « avant » d'une étape et renvoie l'image inverse (pour refaire).
    fn restaurer(&mut self, e: Etape) -> Etape {
        let mut inverse = Etape {
            libelle: e.libelle.clone(),
            ..Default::default()
        };
        if let Some(m) = e.manifeste {
            inverse.manifeste = Some(std::mem::replace(&mut self.manifeste, m));
        }
        if let Some(r) = e.reseau {
            inverse.reseau = Some(std::mem::replace(&mut self.reseau, r));
        }
        if let Some(q) = e.quartiers {
            inverse.quartiers = Some(std::mem::replace(&mut self.quartiers, q));
        }
        if let Some(c) = e.contours {
            inverse.contours = Some(std::mem::replace(&mut self.contours, c));
        }
        if let Some(r) = e.references {
            inverse.references = Some(std::mem::replace(&mut self.references, r));
        }
        if let Some(p) = e.paysage {
            inverse.paysage = Some(std::mem::replace(&mut self.paysage, p));
        }
        if let Some(v) = e.vegetation {
            inverse.vegetation = Some(std::mem::replace(&mut self.vegetation, v));
        }
        for (id, avant) in e.batiments {
            let courant = match avant {
                Some(b) => self.batiments.insert(id, b),
                None => self.batiments.remove(&id),
            };
            inverse.batiments.insert(id, courant);
        }
        for (id, avant) in e.decor {
            let courant = match avant {
                Some(o) => self.decor.insert(id, o),
                None => self.decor.remove(&id),
            };
            inverse.decor.insert(id, courant);
        }
        for ((bx, bz), valeurs) in e.relief {
            let z = self.zone_bloc(bx, bz);
            inverse.relief.insert((bx, bz), self.relief.copier(z));
            self.relief.coller(z, &valeurs);
        }
        for (nom, avant) in e.calques {
            let courant = match avant {
                Some(c) => self.calques.insert(nom.clone(), c),
                None => self.calques.remove(&nom),
            };
            inverse.calques.insert(nom, courant);
        }
        for (id, avant) in e.images {
            if let Some(courant) = self.images_references.insert(id, avant) {
                inverse.images.insert(id, courant);
            }
        }
        for (k, avant) in e.peinture {
            inverse.peinture.insert(k, self.peinture.poser(k, avant));
        }
        inverse
    }

    fn zone_bloc(&self, bx: usize, bz: usize) -> Zone {
        Zone {
            x0: bx * BLOC,
            z0: bz * BLOC,
            x1: ((bx + 1) * BLOC).min(self.relief.nx),
            z1: ((bz + 1) * BLOC).min(self.relief.nz),
        }
    }

    /// Annule la dernière étape. Renvoie son libellé.
    pub fn annuler(&mut self) -> Option<String> {
        self.fin_trait();
        let e = self.passe.pop()?;
        let libelle = e.libelle.clone();
        let inverse = self.restaurer(e);
        self.marquer(&inverse);
        self.futur.push(inverse);
        Some(libelle)
    }

    /// Refait la dernière étape annulée.
    pub fn refaire(&mut self) -> Option<String> {
        self.fin_trait();
        let e = self.futur.pop()?;
        let libelle = e.libelle.clone();
        let inverse = self.restaurer(e);
        self.marquer(&inverse);
        self.passe.push(inverse);
        Some(libelle)
    }

    /// Ajoute une étape annulable (le futur est oublié), puis oublie les plus anciennes au-delà de
    /// [`HISTORIQUE_MAX`] étapes ou de [`HISTORIQUE_OCTETS_MAX`] octets mesurés. La dernière étape reste toujours.
    fn empiler(&mut self, etape: Etape) {
        self.empiler_borne(etape, HISTORIQUE_OCTETS_MAX);
    }

    /// [`Self::empiler`] avec un budget d'octets donné (tests).
    fn empiler_borne(&mut self, etape: Etape, octets_max: usize) {
        self.passe.push(etape);
        self.futur.clear();
        let mut octets: usize = self.passe.iter().map(Etape::octets).sum();
        let mut retirees = 0;
        while self.passe.len() - retirees > 1
            && (self.passe.len() - retirees > HISTORIQUE_MAX || octets > octets_max)
        {
            octets -= self.passe[retirees].octets();
            retirees += 1;
        }
        self.passe.drain(..retirees);
    }

    /// Poids de l'historique (journal de l'éditeur).
    pub fn bilan_historique(&self) -> BilanHistorique {
        let mut b = BilanHistorique {
            passe: self.passe.len(),
            futur: self.futur.len(),
            ..Default::default()
        };
        for e in self.passe.iter().chain(&self.futur) {
            b.octets += e.octets();
            b.copies_reseau += usize::from(e.reseau.is_some());
            b.copies_vegetation += usize::from(e.vegetation.is_some());
            b.copies_manifeste += usize::from(e.manifeste.is_some());
            b.copies_calques += e.calques.values().flatten().count();
        }
        b
    }

    /// Libellés de l'historique (passé, futur).
    pub fn historique(&self) -> (Vec<&str>, Vec<&str>) {
        (
            self.passe.iter().map(|e| e.libelle.as_str()).collect(),
            self.futur.iter().rev().map(|e| e.libelle.as_str()).collect(),
        )
    }

    // ---------------------------------------------------------------- relief

    /// Un coup de pinceau. Les coups successifs d'un même geste forment une seule étape (voir `fin_trait`).
    pub fn pinceau(&mut self, outil: Pinceau, centre: P2, rayon: f64, force: f64, cible: f64) {
        let rayon = rayon.clamp(0.5, 2000.0);
        let zone = self.relief.zone_disque(centre, rayon);
        if zone.vide() {
            return;
        }
        let mut etape = self.trait_en_cours.take().unwrap_or_else(|| Etape {
            libelle: format!("Relief : {}", outil.nom()),
            ..Default::default()
        });
        for (bx, bz) in blocs_de(zone) {
            etape
                .relief
                .entry((bx, bz))
                .or_insert_with(|| self.relief.copier(self.zone_bloc(bx, bz)));
        }
        let m = &self.manifeste;
        let graine = m.graine;
        let bornes = (m.altitude_min_m, m.altitude_max_m);
        self.relief
            .pinceau(outil, centre, rayon, force, cible, graine, bornes);
        self.toucher_relief(zone);
        self.revisions.relief += 1;
        self.trait_en_cours = Some(etape);
    }

    // ---------------------------------------------------------------- peinture du sol

    /// Un coup de pinceau de peinture du sol (`surface` : `None` = gomme), voir [`Peinture::peindre`]. Les coups
    /// successifs d'un même geste forment une seule étape (voir `fin_trait`). Renvoie `false` si des blocs neufs
    /// n'ont pas pu être créés (plafond [`crate::peinture::MAX_BLOCS`]).
    pub fn peindre_sol(
        &mut self,
        surface: Option<Surface>,
        centre: P2,
        rayon: f64,
        durete: f64,
        force: f64,
    ) -> bool {
        if !self.manifeste.contient(centre) {
            return true;
        }
        let libelle = format!("Sol : {}", surface.map_or("gomme", Surface::nom));
        let mut etape = match self.trait_en_cours.take() {
            // Un geste de sculpture en cours (ne devrait pas arriver) : il est clos avant.
            Some(e) if !e.relief.is_empty() => {
                self.trait_en_cours = Some(e);
                self.fin_trait();
                Etape {
                    libelle,
                    ..Default::default()
                }
            }
            Some(e) => e,
            None => Etape {
                libelle,
                ..Default::default()
            },
        };
        for k in Peinture::blocs_disque(&self.manifeste, centre, rayon.min(crate::peinture::RAYON_MAX_M)) {
            etape
                .peinture
                .entry(k)
                .or_insert_with(|| self.peinture.bloc(k).cloned());
        }
        let complet = self
            .peinture
            .peindre(&self.manifeste, surface, centre, rayon, durete, force);
        self.revisions.peinture += 1;
        self.trait_en_cours = Some(etape);
        complet
    }

    /// Peint l'image de densité du biome `(id, palette)`, ou gomme tous les biomes (`None`) : un coup du geste en
    /// cours, fermé par [`Carte::fin_trait`] (une étape d'historique par geste). Au premier coup, le biome absent est
    /// copié dans la carte avec sa palette (la carte ne dépend pas des palettes de l'éditeur) ; un biome gommé en
    /// entier quitte la carte. Paramètres non fiables : identifiant, palette, centre, rayon et force sont vérifiés.
    pub fn peindre_nature(
        &mut self,
        biome: Option<(&str, &mcf_vegetation::Biome)>,
        centre: P2,
        rayon_m: f64,
        force: f64,
    ) -> Result<(), String> {
        if !self.manifeste.contient(centre) {
            return Ok(());
        }
        let c = [centre[0] as f32, centre[1] as f32];
        let (rayon, force) = (rayon_m as f32, force as f32);
        // Bornes vérifiées avant de toucher au geste : un refus ne laisse aucune trace.
        mcf_vegetation::CoucheDensite::default()
            .peindre(c, rayon, force, true)
            .map_err(|e| format!("pinceau de nature : {e}"))?;
        if let Some((id, palette)) = biome
            && !self.vegetation.biomes.contains_key(id)
        {
            if !mcf_vegetation::fichier::id_prereglage_valide(id) {
                return Err(format!("biome : identifiant invalide « {id} »"));
            }
            palette.valider().map_err(|e| format!("biome {id} : {e}"))?;
            if self.vegetation.biomes.len() >= mcf_vegetation::biome::MAX_BIOMES {
                return Err(format!(
                    "trop de biomes peints ({} au plus)",
                    mcf_vegetation::biome::MAX_BIOMES
                ));
            }
        }
        let touches: Vec<String> = match biome {
            Some((id, _)) => vec![id.to_owned()],
            None => {
                // Gomme : elle agit jusqu'à `rayon` + la marge de la lecture bilinéaire.
                let r = rayon + mcf_vegetation::densite::MARGE_GOMME_M;
                let boite = mcf_vegetation::Boite {
                    min: [c[0] - r, c[1] - r],
                    max: [c[0] + r, c[1] + r],
                };
                self.vegetation
                    .biomes
                    .iter()
                    .filter(|(_, b)| b.densite.boite().is_some_and(|x| x.recoupe(&boite)))
                    .map(|(id, _)| id.clone())
                    .collect()
            }
        };
        if touches.is_empty() {
            return Ok(());
        }
        let libelle = format!("Nature : {}", biome.map_or("gomme", |(id, _)| id));
        let mut etape = match self.trait_en_cours.take() {
            // Un geste de sculpture en cours (ne devrait pas arriver) : il est clos avant.
            Some(e) if !e.relief.is_empty() => {
                self.trait_en_cours = Some(e);
                self.fin_trait();
                Etape {
                    libelle,
                    ..Default::default()
                }
            }
            Some(e) => e,
            None => Etape {
                libelle,
                ..Default::default()
            },
        };
        // Copie « avant » prise une fois par geste : les tuiles de densité sont partagées (`Arc`), elle est légère.
        if etape.vegetation.is_none() {
            etape.vegetation = Some(self.vegetation.clone());
        }
        for id in touches {
            if let Some((_, palette)) = biome
                && !self.vegetation.biomes.contains_key(&id)
            {
                let graine = graine_biome(&id);
                self.vegetation.biomes.insert(
                    id.clone(),
                    mcf_vegetation::BiomeCarte {
                        biome: palette.clone(),
                        graine,
                        densite: mcf_vegetation::CoucheDensite::default(),
                    },
                );
            }
            let Some(b) = self.vegetation.biomes.get_mut(&id) else {
                continue;
            };
            // Bornes déjà vérifiées : un refus ici ne peut pas arriver.
            let _ = b.densite.peindre(c, rayon, force, biome.is_none());
            if b.densite.is_empty() {
                self.vegetation.biomes.remove(&id);
            }
        }
        self.revisions.vegetation += 1;
        self.trait_en_cours = Some(etape);
        Ok(())
    }

    /// Remplit une zone de peinture du sol (place, quai) : une étape d'historique. Voir [`Peinture::remplir_zone`].
    pub fn peindre_zone(
        &mut self,
        surface: Option<Surface>,
        zone: &[P2],
        fondu_m: f64,
    ) -> Result<(), String> {
        self.fin_trait();
        crate::peinture::valider_zone(&self.manifeste, zone)?;
        let mut etape = Etape {
            libelle: format!("Zone de sol : {}", surface.map_or("gomme", Surface::nom)),
            ..Default::default()
        };
        for k in Peinture::blocs_zone(&self.manifeste, zone) {
            etape.peinture.insert(k, self.peinture.bloc(k).cloned());
        }
        let complet = self
            .peinture
            .remplir_zone(&self.manifeste, surface, zone, fondu_m);
        // Seuls les blocs réellement changés comptent (une zone en dehors de toute peinture gommée : rien).
        etape
            .peinture
            .retain(|k, avant| self.peinture.bloc(*k) != avant.as_ref());
        if !etape.vide() {
            self.marquer(&etape);
            self.empiler(etape);
        }
        if complet {
            Ok(())
        } else {
            Err(format!(
                "zone peinte en partie : plafond de {} blocs de peinture atteint",
                crate::peinture::MAX_BLOCS
            ))
        }
    }

    /// Termine le geste de sculpture en cours (une seule annulation pour tout le geste).
    pub fn fin_trait(&mut self) {
        if let Some(e) = self.trait_en_cours.take()
            && !e.vide()
        {
            self.marquer(&e);
            self.empiler(e);
        }
    }

    // ---------------------------------------------------------------- dérivés

    /// Rectangles `(min, max)` (m) du terrain final refaits depuis la version `vu` d'un affichage (à appeler après
    /// [`Carte::derive`]) : vide s'il est à jour, `None` s'il faut tout refaire (première fois, trop de retard, calcul
    /// complet entre-temps). Les mises à jour sautées par l'affichage sont cumulées.
    pub fn rectangles_terrain(&self, vu: Option<u64>) -> Option<Vec<[P2; 2]>> {
        let vu = vu?;
        if vu == self.version_terrain {
            return Some(Vec::new());
        }
        let mut attendu = vu;
        let mut blocs = BTreeSet::new();
        for m in self.historique_terrain.iter().filter(|m| m.a > vu) {
            if m.de != attendu {
                return None;
            }
            blocs.extend(m.blocs.as_ref()?.iter().copied());
            attendu = m.a;
        }
        if attendu != self.version_terrain {
            return None;
        }
        Some(
            blocs
                .into_iter()
                .map(|b| self.relief.rectangle_zone(self.relief.zone_bloc_terrain(b)))
                .collect(),
        )
    }

    /// Version actuelle du terrain final (voir [`Carte::rectangles_terrain`]).
    pub fn version_terrain(&self) -> u64 {
        self.version_terrain
    }

    /// Note des échantillons du relief source modifiés (dérivés à refaire autour).
    fn toucher_relief(&mut self, z: Zone) {
        let z = Zone {
            x0: z.x0.saturating_sub(1),
            z0: z.z0.saturating_sub(1),
            x1: (z.x1 + 1).min(self.relief.nx),
            z1: (z.z1 + 1).min(self.relief.nz),
        };
        self.relief_touche = Some(self.relief_touche.map_or(z, |t| t.union(z)));
    }

    /// Dérivés à jour (recalcule ce qui a changé). Après une retouche du réseau ou du relief, seuls les profils en
    /// long et les blocs de terrain concernés sont refaits (voir [`MajTerrain`]) ; le résultat est identique à un
    /// calcul complet (test `derives_incrementaux_identiques`).
    pub fn derive(&mut self) -> &Derive {
        let r = self.revisions;
        let sources_a_jour = self.derive.as_ref().is_some_and(|d| {
            d.revisions.reseau == r.reseau
                && d.revisions.relief == r.relief
                && d.revisions.manifeste == r.manifeste
                && d.revisions.paysage == r.paysage
        });
        let bati_a_jour = self.derive.as_ref().is_some_and(|d| {
            d.revisions.batiments == r.batiments && d.version_couloirs == self.version_couloirs
        });
        if !(sources_a_jour && bati_a_jour) {
            let relief_touche = self.relief_touche.take();
            let ancien = self.derive.take();
            let nouveau = match ancien {
                // Seul le bâti (ou les couloirs des rampes) a bougé : seulement les déblais des fondations (ni réseau,
                // ni îlots, ni rivières).
                Some(d) if sources_a_jour && relief_touche.is_none() => self.derive_deblais(d),
                ancien => match ancien.filter(|d| {
                    d.revisions.manifeste == r.manifeste
                        && d.terrain.nx == self.relief.nx
                        && d.terrain.nz == self.relief.nz
                        && (d.revisions.relief == r.relief || relief_touche.is_some())
                }) {
                    Some(d) => self.derive_partiel(d, relief_touche),
                    None => self.derive_complet(),
                },
            };
            let maj = nouveau.maj_terrain.clone();
            self.version_terrain = maj.a;
            if maj.a != maj.de {
                if maj.blocs.is_none() {
                    self.historique_terrain.clear();
                }
                self.historique_terrain.push_back(maj);
                while self.historique_terrain.len() > HISTORIQUE_TERRAIN {
                    self.historique_terrain.pop_front();
                }
            }
            self.derive = Some(nouveau);
        }
        let d = self.derive.get_or_insert_with(Derive::default);
        d.revisions = r;
        d
    }

    /// Dérivés déjà calculés et à jour des sources, sans recalcul (`None` : appeler [`Carte::derive`] avant). Permet
    /// de lire les dérivés et les sources en même temps. Le bâti n'entre pas dans ce contrôle : après une retouche
    /// d'un bâtiment avec fondation, ses déblais et son assise restent ceux d'avant jusqu'au prochain
    /// [`Carte::derive`].
    pub fn derive_a_jour(&self) -> Option<&Derive> {
        let r = self.revisions;
        self.derive.as_ref().filter(|d| {
            d.revisions.reseau == r.reseau
                && d.revisions.relief == r.relief
                && d.revisions.manifeste == r.manifeste
                && d.revisions.paysage == r.paysage
        })
    }

    fn derive_complet(&self) -> Derive {
        let profils = &self.manifeste.profils;
        let geo = geometrie::calculer(&self.reseau, profils);
        let altitudes = relief::altitudes_reseau(
            &self.reseau,
            &geo,
            &self.relief,
            profils,
            self.manifeste.niveau_eau_m,
        );
        // Les routes dessinent leur revêtement ; seul le relief sculpté porte leurs pentes.
        let mut terrain = self.relief.clone();
        let rivieres = self.profils_rivieres();
        paysage::creuser_rivieres(
            &mut terrain,
            &self.relief,
            rivieres.values().map(|(r, p)| (r, p)),
            None,
        );
        let assises = fondations::assises(&self.batiments, &self.relief);
        let couloirs = fondations::couloirs_retenus(&self.couloirs, &self.batiments, &assises);
        fondations::creuser_deblais(&mut terrain, &assises, &couloirs, None);
        let grottes = self.geo_grottes();
        let ilots = ilots::calculer(&self.reseau, &geo, profils);
        let version = self.version_terrain + 1;
        Derive {
            geo,
            altitudes,
            ilots,
            terrain: Arc::new(terrain),
            rivieres,
            grottes,
            assises,
            couloirs,
            version_couloirs: self.version_couloirs,
            revisions: self.revisions,
            maj_terrain: MajTerrain {
                de: version - 1,
                a: version,
                blocs: None,
            },
        }
    }

    /// Reprend les dérivés `d` : profils inchangés gardés, blocs de terrain refaits autour de ce qui a bougé.
    fn derive_partiel(&self, d: Derive, relief_touche: Option<Zone>) -> Derive {
        let profils = &self.manifeste.profils;
        let reseau_change = d.revisions.reseau != self.revisions.reseau;
        let geo = if reseau_change {
            geometrie::calculer_depuis(&self.reseau, profils, Some(&d.geo))
        } else {
            d.geo.clone()
        };
        let rect_relief = relief_touche
            .filter(|z| !z.vide())
            .map(|z| self.relief.rectangle_zone(z));
        let altitudes = relief::altitudes_reseau_depuis(
            &self.reseau,
            &geo,
            &self.relief,
            profils,
            self.manifeste.niveau_eau_m,
            Some(&relief::Reprise {
                geo: &d.geo,
                altitudes: &d.altitudes,
                relief_touche: rect_relief,
            }),
        );
        // Une retouche du réseau n'invalide aucun bloc de terrain. Seuls le relief sculpté et le paysage comptent.
        let mut blocs = BTreeSet::new();
        let terrain_src = &self.relief;
        if let Some([a, b]) = rect_relief {
            blocs.extend(terrain_src.blocs_rectangle(a, b));
        }
        // Rivières et grottes : blocs autour de celles qui ont changé (ancien et nouvel état). Le profil de l'eau se
        // lit sur le relief source : il est refait si le relief ou le paysage a bougé.
        let paysage_change = d.revisions.paysage != self.revisions.paysage;
        let rivieres = if paysage_change || rect_relief.is_some() {
            self.profils_rivieres()
        } else {
            d.rivieres.clone()
        };
        let ids: BTreeSet<Id> = d.rivieres.keys().chain(rivieres.keys()).copied().collect();
        for id in ids {
            let (avant, apres) = (d.rivieres.get(&id), rivieres.get(&id));
            if avant == apres {
                continue;
            }
            for (r, p) in [avant, apres].into_iter().flatten() {
                if let Some([a, b]) = p.englobant(r.portee_m() + 1.0) {
                    blocs.extend(terrain_src.blocs_rectangle(a, b));
                }
            }
        }
        let grottes = if paysage_change {
            self.geo_grottes()
        } else {
            d.grottes.clone()
        };
        let ids: BTreeSet<Id> = d.grottes.keys().chain(grottes.keys()).copied().collect();
        for id in ids {
            let (avant, apres) = (d.grottes.get(&id), grottes.get(&id));
            if avant == apres {
                continue;
            }
            for g in [avant, apres].into_iter().flatten() {
                if let Some([a, b]) = g.englobant(g.demi_largeur + 2.0) {
                    blocs.extend(terrain_src.blocs_rectangle(a, b));
                }
            }
        }
        // Fondations : blocs des assises changées (le relief sous un bâtiment change son `y0`).
        let assises = fondations::assises(&self.batiments, &self.relief);
        blocs.extend(fondations::blocs_changes(terrain_src, &d.assises, &assises));
        // Couloirs des rampes amont (F4 b) : blocs des couloirs changés.
        let couloirs = fondations::couloirs_retenus(&self.couloirs, &self.batiments, &assises);
        blocs.extend(fondations::blocs_couloirs_changes(
            terrain_src,
            &d.couloirs,
            &couloirs,
        ));
        let mut terrain = d.terrain;
        // Aucun bloc à refaire : le terrain partagé n'est pas recopié.
        if !blocs.is_empty() {
            self.refaire_blocs(
                Arc::make_mut(&mut terrain),
                &rivieres,
                &assises,
                &couloirs,
                &blocs,
            );
        }
        let ilots = if reseau_change {
            ilots::calculer(&self.reseau, &geo, profils)
        } else {
            d.ilots
        };
        let version = self.version_terrain;
        let maj_terrain = if blocs.is_empty() {
            MajTerrain {
                de: version,
                a: version,
                blocs: Some(blocs),
            }
        } else {
            MajTerrain {
                de: version,
                a: version + 1,
                blocs: Some(blocs),
            }
        };
        Derive {
            geo,
            altitudes,
            ilots,
            terrain,
            rivieres,
            grottes,
            assises,
            couloirs,
            version_couloirs: self.version_couloirs,
            revisions: self.revisions,
            maj_terrain,
        }
    }

    /// Remet les blocs `blocs` du terrain final `t` à partir du relief source : rivières, puis déblais des
    /// fondations et couloirs des rampes. Même résultat que le calcul complet sur ces blocs.
    fn refaire_blocs(
        &self,
        t: &mut Relief,
        rivieres: &BTreeMap<Id, (Riviere, ProfilRiviere)>,
        assises: &BTreeMap<Id, Assise>,
        couloirs: &BTreeMap<Id, Vec<CouloirRampe>>,
        blocs: &BTreeSet<(usize, usize)>,
    ) {
        for &bloc in blocs {
            let zone = self.relief.zone_bloc_terrain(bloc);
            t.coller(zone, &self.relief.copier(zone));
        }
        paysage::creuser_rivieres(
            t,
            &self.relief,
            rivieres.values().map(|(r, p)| (r, p)),
            Some(blocs),
        );
        fondations::creuser_deblais(t, assises, couloirs, Some(blocs));
    }

    /// Reprend les dérivés `d` quand seul le bâti (ou les couloirs des rampes) a changé : assises et couloirs
    /// recalculés, blocs des assises et des couloirs changés refaits, tout le reste gardé sans copie.
    fn derive_deblais(&self, mut d: Derive) -> Derive {
        let assises = fondations::assises(&self.batiments, &self.relief);
        let couloirs = fondations::couloirs_retenus(&self.couloirs, &self.batiments, &assises);
        let mut blocs = fondations::blocs_changes(&self.relief, &d.assises, &assises);
        blocs.extend(fondations::blocs_couloirs_changes(
            &self.relief,
            &d.couloirs,
            &couloirs,
        ));
        let version = self.version_terrain;
        if !blocs.is_empty() {
            self.refaire_blocs(
                Arc::make_mut(&mut d.terrain),
                &d.rivieres,
                &assises,
                &couloirs,
                &blocs,
            );
        }
        d.maj_terrain = MajTerrain {
            de: version,
            a: if blocs.is_empty() { version } else { version + 1 },
            blocs: Some(blocs),
        };
        d.assises = assises;
        d.couloirs = couloirs;
        d.version_couloirs = self.version_couloirs;
        d.revisions = self.revisions;
        d
    }

    /// Donne les couloirs des rampes côté amont (F4 b), calculés par l'appelant (éditeur, jeu, serveur) avec
    /// `mcf_monde::fondations::couloirs_rampes` sur le relief source, après la lecture des modèles. Le prochain
    /// [`Carte::derive`] refait seulement les blocs des couloirs changés. Mêmes couloirs qu'avant : rien ne change
    /// (aucune version nouvelle). Les listes vides sont ignorées ; le filtre est [`fondations::couloirs_retenus`].
    pub fn fixer_couloirs(&mut self, mut couloirs: BTreeMap<Id, Vec<CouloirRampe>>) {
        couloirs.retain(|_, v| !v.is_empty());
        if couloirs != self.couloirs {
            self.couloirs = couloirs;
            self.version_couloirs += 1;
        }
    }

    /// Couloirs donnés par le dernier [`Carte::fixer_couloirs`] (avant le filtre ; les couloirs creusés sont dans
    /// [`Derive::couloirs`]).
    pub fn couloirs(&self) -> &BTreeMap<Id, Vec<CouloirRampe>> {
        &self.couloirs
    }

    /// Version des couloirs donnés : croît à chaque changement par [`Carte::fixer_couloirs`].
    pub fn version_couloirs(&self) -> u64 {
        self.version_couloirs
    }

    /// Profils de l'eau des rivières, lus sur le relief source (un point tous les 2 m : rapide).
    fn profils_rivieres(&self) -> BTreeMap<Id, (Riviere, ProfilRiviere)> {
        self.paysage
            .rivieres
            .iter()
            .map(|(id, r)| (*id, (r.clone(), r.profil(&self.relief))))
            .collect()
    }

    fn geo_grottes(&self) -> BTreeMap<Id, GeoGrotte> {
        self.paysage
            .grottes
            .iter()
            .map(|(id, g)| (*id, g.geo()))
            .collect()
    }

    // ---------------------------------------------------------------- commandes

    /// Végétation : bornes de `mcf_vegetation`, puis zones et pinceaux dans les limites de la carte.
    pub fn valider_vegetation(&self) -> Result<(), String> {
        let v = &self.vegetation;
        v.valider().map_err(|e| format!("végétation : {e}"))?;
        let dedans = |p: [f32; 2]| self.manifeste.contient([f64::from(p[0]), f64::from(p[1])]);
        for z in &v.zones {
            if !z.polygone.points().iter().all(|p| dedans(*p)) {
                return Err(format!("végétation : zone {} hors de la carte", z.id));
            }
        }
        if !v.pinceaux.tous().iter().all(|p| dedans(p.centre)) {
            return Err("végétation : pinceau hors de la carte".into());
        }
        for (id, b) in &v.biomes {
            if let Some(boite) = b.densite.boite() {
                // Une tuile déborde d'au plus une cellule (64 m) : son centre doit être dans la carte.
                let c = boite.agrandie(-mcf_vegetation::TAILLE_CELLULE_M / 2.0);
                if !(dedans(c.min) && dedans(c.max)) {
                    return Err(format!("végétation : biome {id} peint hors de la carte"));
                }
            }
        }
        Ok(())
    }

    /// Remplace toute la végétation (une étape d'historique). Refusée si elle est invalide.
    pub fn remplacer_vegetation(&mut self, vegetation: VegetationCarte) -> Result<(), String> {
        self.modifier("Modifier la végétation", |tx| {
            *tx.vegetation() = vegetation;
            Ok(())
        })
    }

    /// Pose un marqueur.
    pub fn poser_marqueur(
        &mut self,
        nom: &str,
        (icone, couleur): (&str, [u8; 3]),
        position: P2,
    ) -> Result<Id, String> {
        self.modifier("Poser un marqueur", |tx| {
            let p = tx.paysage();
            if p.marqueurs.len() >= paysage::MAX_MARQUEURS {
                return Err("trop de marqueurs".into());
            }
            let id = Id::nouveau();
            p.marqueurs.insert(
                id,
                paysage::Marqueur {
                    nom: nom.trim().to_owned(),
                    icone: icone.to_owned(),
                    couleur,
                    position,
                    note: String::new(),
                    genre: String::new(),
                    lacet_deg: 0.0,
                    proprietes: BTreeMap::new(),
                },
            );
            Ok(id)
        })
    }

    /// Trace une rivière de la source (premier point) vers l'embouchure.
    pub fn tracer_riviere(&mut self, points: &[P2], largeur_m: f64, profondeur_m: f64) -> Result<Id, String> {
        let points = paysage::nettoyer_trace(points);
        self.modifier("Tracer une rivière", |tx| {
            let p = tx.paysage();
            if p.rivieres.len() >= paysage::MAX_RIVIERES {
                return Err("trop de rivières".into());
            }
            let id = Id::nouveau();
            p.rivieres.insert(
                id,
                Riviere {
                    nom: String::new(),
                    points,
                    largeur_m,
                    profondeur_m,
                    cascades: Vec::new(),
                },
            );
            Ok(id)
        })
    }

    /// Pose une cascade de `hauteur_m` sur la rivière `id`, au point de son axe le plus proche de `p` (à moins de
    /// `marge` mètres du lit).
    pub fn poser_cascade(&mut self, id: Id, p: P2, hauteur_m: f64, marge: f64) -> Result<f64, String> {
        let r = self.paysage.rivieres.get(&id).ok_or("rivière introuvable")?;
        let (d, ecart) = r.abscisse_de(p).ok_or("rivière sans axe")?;
        if ecart > r.largeur_m * 0.5 + marge {
            return Err("cliquez sur la rivière".into());
        }
        self.modifier("Poser une cascade", |tx| {
            let r = tx.paysage().rivieres.get_mut(&id).ok_or("rivière introuvable")?;
            if r.cascades.len() >= paysage::MAX_CASCADES {
                return Err("trop de cascades sur cette rivière".into());
            }
            r.cascades.push(paysage::Cascade {
                distance_m: d,
                hauteur_m,
                fin_m: None,
                niveau_amont_m: None,
            });
            Ok(d)
        })
    }

    /// Creuse une grotte ou un autre ouvrage souterrain. Sans `profondeur`, l'entrée est au premier point (sols
    /// proposés selon le terrain, sortie au dernier point pour les tunnels) ; avec, l'ouvrage est enterré,
    /// voûte à `profondeur` mètres sous le terrain.
    pub fn creuser_grotte(
        &mut self,
        points: &[P2],
        genre: paysage::GenreSouterrain,
        (largeur_m, hauteur_m): (f64, f64),
        profondeur: Option<f64>,
    ) -> Result<Id, String> {
        let points = paysage::nettoyer_trace(points);
        let m = self.manifeste.clone();
        let terrain = &self.derive().terrain;
        let sols = match profondeur {
            None if genre == paysage::GenreSouterrain::Tunnel => paysage::sols_tunnel(&points, terrain),
            None => paysage::proposer_sols(&points, terrain, hauteur_m, &m),
            Some(p) => paysage::sols_enterres(&points, terrain, hauteur_m, p, &m),
        };
        let libelle = format!("Creuser : {}", genre.nom());
        self.modifier(&libelle, |tx| {
            let p = tx.paysage();
            if p.grottes.len() >= paysage::MAX_GROTTES {
                return Err("trop de grottes".into());
            }
            let id = Id::nouveau();
            p.grottes.insert(
                id,
                paysage::Grotte {
                    nom: String::new(),
                    genre,
                    points,
                    sols,
                    largeur_m,
                    hauteur_m,
                },
            );
            Ok(id)
        })
    }

    /// Trace une route.
    pub fn tracer_route(
        &mut self,
        classe: ClasseRoute,
        chemin: &[P2],
        accroche: f64,
    ) -> Result<Vec<Id>, String> {
        self.modifier(&format!("Tracer : {}", classe.nom()), |tx| {
            let (r, m) = tx.reseau_et_manifeste();
            r.tracer(classe, chemin, accroche, m)
        })
    }

    /// Verrouille ou déverrouille tous les tracés de route en une seule étape annulable.
    pub fn verrouiller_routes(&mut self, verrou: bool) -> Result<usize, String> {
        let n = self
            .reseau
            .troncons
            .values()
            .filter(|t| t.verrou != verrou)
            .count();
        if n == 0 {
            return Ok(0);
        }
        let titre = if verrou {
            "Verrouiller toutes les routes"
        } else {
            "Déverrouiller toutes les routes"
        };
        self.modifier(titre, |tx| {
            for t in tx.reseau().troncons.values_mut() {
                t.verrou = verrou;
            }
            Ok(n)
        })
    }

    /// Fusionne les enchaînements du réseau ou seulement la chaîne du tronçon choisi.
    /// Une action sans effet ne doit ni remplir l’historique ni effacer un rétablissement.
    pub fn fusionner_troncons(&mut self, depart: Option<Id>) -> Result<(usize, Option<Id>), String> {
        let mut reseau = self.reseau.clone();
        let resultat = reseau.fusionner_enchainements(depart);
        if resultat.0 == 0 {
            return Ok(resultat);
        }
        self.modifier("Fusionner les tronçons", |tx| {
            *tx.reseau() = reseau;
            Ok(resultat)
        })
    }

    /// Affecte l'îlot qui contient `repere` (remplace une affectation existante du même îlot).
    pub fn affecter(&mut self, repere: P2, famille: Famille, densite: Densite) -> Result<Id, String> {
        let contour = {
            let d = self.derive();
            ilots::ilot_en(&d.ilots, repere).map(|i| i.contour.clone())
        };
        let Some(contour) = contour else {
            return Err("aucun îlot ici : fermez-le par des routes, ou dessinez une zone libre".into());
        };
        self.modifier(&format!("Quartier : {} {}", famille.nom(), densite.nom()), |tx| {
            let q = tx.quartiers();
            q.affectations
                .retain(|_, a| !polygone::contient(&contour, a.repere));
            let id = Id::nouveau();
            q.affectations.insert(
                id,
                Affectation {
                    repere,
                    famille,
                    densite,
                    nom: String::new(),
                },
            );
            Ok(id)
        })
    }

    /// Ajoute une zone libre.
    pub fn ajouter_zone(
        &mut self,
        polygone_: Vec<P2>,
        famille: Famille,
        densite: Densite,
    ) -> Result<Id, String> {
        self.modifier("Zone libre", |tx| {
            let id = Id::nouveau();
            tx.quartiers().zones.insert(
                id,
                ZoneLibre {
                    polygone: polygone::oriente_positif(&polygone_),
                    famille,
                    densite,
                    nom: String::new(),
                    genre: String::new(),
                    proprietes: BTreeMap::new(),
                },
            );
            Ok(id)
        })
    }

    /// Redessine le contour d'une zone libre (sommets déplacés, ajoutés ou retirés). Les bâtiments déjà posés ne
    /// bougent pas : relotir la zone pour les refaire.
    pub fn remodeler_zone(&mut self, id: Id, polygone_: Vec<P2>) -> Result<(), String> {
        if polygone_.len() < 3 {
            return Err("une zone a au moins 3 sommets".into());
        }
        if !polygone::est_simple(&polygone_) {
            return Err("ses bords se croiseraient".into());
        }
        if !polygone_.iter().all(|p| self.manifeste.contient(*p)) {
            return Err("un sommet sortirait de la carte".into());
        }
        self.modifier("Modifier une zone libre", |tx| {
            let z = tx
                .quartiers()
                .zones
                .get_mut(&id)
                .ok_or_else(|| "zone introuvable".to_string())?;
            z.polygone = polygone::oriente_positif(&polygone_);
            Ok(())
        })
    }

    /// Surface constructible et réglages d'une affectation ou d'une zone libre.
    fn cible_lotissement(&mut self, id: Id) -> Option<(Vec<P2>, Famille, Densite, u64)> {
        let graine = self.manifeste.graine;
        if let Some(a) = self.quartiers.affectations.get(&id).cloned() {
            let d = self.derive();
            let i = ilots::ilot_en(&d.ilots, a.repere)?;
            return Some((i.interieur.clone()?, a.famille, a.densite, graine ^ i.cle));
        }
        let z = self.quartiers.zones.get(&id)?;
        Some((z.polygone.clone(), z.famille, z.densite, graine ^ id.0))
    }

    /// Ajoute un contour nommé (polygone simple, nom unique).
    pub fn ajouter_contour(
        &mut self,
        nom: &str,
        usage: UsageContour,
        polygone_: Vec<P2>,
    ) -> Result<Id, String> {
        self.modifier(&format!("Contour : {nom}"), |tx| {
            if tx.carte().contours.par_nom(nom).is_some() {
                return Err(format!("un contour s'appelle déjà « {nom} »"));
            }
            let id = Id::nouveau();
            tx.contours().contours.insert(
                id,
                Contour {
                    nom: nom.to_owned(),
                    usage,
                    polygone: polygone::oriente_positif(&polygone_),
                },
            );
            Ok(id)
        })
    }

    /// Creuse un plan d'eau relevé sur un calque (`releve::Eau`) : à l'intérieur, le relief descend sous `niveau`
    /// jusqu'à `profondeur` mètres, en pente douce sur `rive` mètres depuis le bord ; il n'est jamais relevé. Le
    /// niveau d'eau global de la carte devient `niveau`. Une seule étape d'historique. Renvoie le nombre
    /// d'échantillons abaissés.
    pub fn creuser_eau(
        &mut self,
        eau: &releve::Eau,
        niveau: f64,
        profondeur: f64,
        rive: f64,
    ) -> Result<usize, String> {
        self.fin_trait();
        let m = &self.manifeste;
        if !(niveau.is_finite() && (m.altitude_min_m..=m.altitude_max_m).contains(&niveau)) {
            return Err("niveau d'eau hors de la plage d'altitude de la carte".into());
        }
        if !(profondeur.is_finite() && (0.5..=500.0).contains(&profondeur)) {
            return Err("profondeur hors limites (0,5 à 500 m)".into());
        }
        if !(rive.is_finite() && (0.0..=2000.0).contains(&rive)) {
            return Err("largeur de rive hors limites (0 à 2 000 m)".into());
        }
        let fond = (niveau - profondeur).max(m.altitude_min_m);
        let bord = (niveau + 0.2).min(m.altitude_max_m);
        // Échantillons couvrant le plan d'eau, plus un rang autour (les échantillons secs servent de rivage).
        let (a, b) = eau.englobant();
        let r = &self.relief;
        let indice = |v: f64, o: f64| ((v - o) / r.resolution).floor();
        let borne = |v: f64, n: usize| v.clamp(0.0, n as f64) as usize;
        let zone = Zone {
            x0: borne(indice(a[0], r.origine[0]) - 1.0, r.nx),
            z0: borne(indice(a[1], r.origine[1]) - 1.0, r.nz),
            x1: borne(indice(b[0], r.origine[0]) + 3.0, r.nx),
            z1: borne(indice(b[1], r.origine[1]) + 3.0, r.nz),
        };
        if zone.vide() {
            return Err("le plan d'eau est hors de la carte".into());
        }
        let (w, h) = (zone.x1 - zone.x0, zone.z1 - zone.z0);
        let mut dedans = releve::Masque::vide(w, h);
        for iz in 0..h {
            for ix in 0..w {
                if eau.contient(r.position(zone.x0 + ix, zone.z0 + iz)) {
                    dedans.v[iz * w + ix] = true;
                }
            }
        }
        if dedans.compte() == 0 {
            return Err("aucun échantillon de relief dans ce plan d'eau (trop petit ?)".into());
        }
        // Distance au rivage (échantillon sec le plus proche), en mètres.
        let distance = releve::distance_a(&dedans, false);
        let pas = r.resolution / f64::from(releve::PAS_DROIT);
        let mut etape = Etape {
            libelle: "Relevé : plan d'eau".into(),
            ..Default::default()
        };
        if self.manifeste.niveau_eau_m != Some(niveau) {
            etape.manifeste = Some(self.manifeste.clone());
            self.manifeste.niveau_eau_m = Some(niveau);
        }
        for (bx, bz) in blocs_de(zone) {
            etape
                .relief
                .entry((bx, bz))
                .or_insert_with(|| self.relief.copier(self.zone_bloc(bx, bz)));
        }
        let mut abaisses = 0;
        for iz in 0..h {
            for ix in 0..w {
                let k = iz * w + ix;
                if !dedans.v[k] {
                    continue;
                }
                let d = f64::from(distance[k]) * pas;
                let t = if rive <= 0.0 { 1.0 } else { (d / rive).min(1.0) };
                let lisse = t * t * (3.0 - 2.0 * t);
                let cible = (bord + (fond - bord) * lisse) as f32;
                let i = self.relief.index(zone.x0 + ix, zone.z0 + iz);
                if self.relief.h[i] > cible {
                    self.relief.h[i] = cible;
                    abaisses += 1;
                }
            }
        }
        self.marquer(&etape);
        self.empiler(etape);
        Ok(abaisses)
    }

    /// Relief tiré d'un calque de référence en niveaux de gris (convention `docs/CONVENTION_CARTES_SOURCE.md`) :
    /// sous l'image, chaque échantillon prend l'altitude `bas + niveaux(gris) × (haut − bas)` (noir = `bas`, blanc =
    /// `haut` ; `niveaux` rééquilibre clair et foncé). Un calque **en couleurs** est refusé (c'est la carte couleurs, pas la
    /// carte de relief : la lire en gris inverserait montagnes et plaines).
    /// Un pixel transparent ne porte pas de donnée : le relief y reste tel quel. `lissage_m` adoucit les marches des
    /// 256 niveaux de gris (moyenne glissante, 0 = aucune). Une seule étape d'historique ; renvoie le nombre
    /// d'échantillons modifiés.
    pub fn relief_depuis_reference(
        &mut self,
        id: Id,
        bas: f64,
        haut: f64,
        lissage_m: f64,
        niveaux: &crate::relief_image::Niveaux,
    ) -> Result<usize, String> {
        use crate::relief_image::{LISSAGE_MAX_M, altitude_sous, lisser, part_coloree};
        self.fin_trait();
        let (min, max) = (self.manifeste.altitude_min_m, self.manifeste.altitude_max_m);
        let plage = min..=max;
        if !(plage.contains(&bas) && plage.contains(&haut) && bas < haut) {
            return Err(format!(
                "altitudes du noir et du blanc : dans la plage de la carte ({min} à {max} m), noir plus bas que blanc"
            ));
        }
        if !(lissage_m.is_finite() && (0.0..=LISSAGE_MAX_M).contains(&lissage_m)) {
            return Err(format!("lissage hors limites (0 à {LISSAGE_MAX_M} m)"));
        }
        niveaux.valider()?;
        let reference = self
            .references
            .references
            .get(&id)
            .ok_or("calque de référence introuvable")?
            .clone();
        let image = self
            .images_references
            .get(&id)
            .ok_or("image du calque absente")?
            .clone();
        let couleur = part_coloree(&image);
        if couleur > 0.05 {
            return Err(format!(
                "« {} » est en couleurs ({:.0} % des pixels) : choisissez le calque de relief en niveaux de gris",
                reference.nom,
                couleur * 100.0
            ));
        }
        // Échantillons sous l'emprise du calque.
        let coins = reference.coins();
        let (a, b) = coins
            .iter()
            .fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(a, b), c| {
                ([a[0].min(c[0]), a[1].min(c[1])], [b[0].max(c[0]), b[1].max(c[1])])
            });
        let r = &self.relief;
        let indice = |v: f64, o: f64| ((v - o) / r.resolution).floor();
        let borne = |v: f64, n: usize| v.clamp(0.0, n as f64) as usize;
        let zone = Zone {
            x0: borne(indice(a[0], r.origine[0]), r.nx),
            z0: borne(indice(a[1], r.origine[1]), r.nz),
            x1: borne(indice(b[0], r.origine[0]) + 2.0, r.nx),
            z1: borne(indice(b[1], r.origine[1]) + 2.0, r.nz),
        };
        if zone.vide() {
            return Err("le calque est hors de la carte".into());
        }
        let (w, h) = (zone.x1 - zone.x0, zone.z1 - zone.z0);
        let mut cible = vec![f32::NAN; w * h];
        for iz in 0..h {
            for ix in 0..w {
                let p = r.position(zone.x0 + ix, zone.z0 + iz);
                if let Some(alt) = altitude_sous(&reference, &image, p, bas, haut, niveaux) {
                    cible[iz * w + ix] = alt as f32;
                }
            }
        }
        let rayon = (lissage_m / r.resolution).round() as usize;
        lisser(&mut cible, w, h, rayon);
        let mut etape = Etape {
            libelle: "Relief depuis un calque".into(),
            ..Default::default()
        };
        for (bx, bz) in blocs_de(zone) {
            etape
                .relief
                .entry((bx, bz))
                .or_insert_with(|| self.relief.copier(self.zone_bloc(bx, bz)));
        }
        let mut modifies = 0;
        for iz in 0..h {
            for ix in 0..w {
                let v = cible[iz * w + ix];
                if v.is_nan() {
                    continue;
                }
                let v = v.clamp(min as f32, max as f32);
                let i = self.relief.index(zone.x0 + ix, zone.z0 + iz);
                if self.relief.h[i] != v {
                    self.relief.h[i] = v;
                    modifies += 1;
                }
            }
        }
        if modifies == 0 {
            return Err("aucun échantillon de relief modifié (calque transparent, hors de la carte, ou déjà appliqué)".into());
        }
        self.marquer(&etape);
        self.empiler(etape);
        Ok(modifies)
    }

    /// Un coup de pinceau sur un calque de relief en niveaux de gris (`centre` et `rayon_m` en mètres de carte). Les
    /// coups d'un même geste forment une seule étape d'historique (voir `fin_trait`). Un calque en couleurs est refusé.
    pub fn peindre_reference(
        &mut self,
        id: Id,
        mode: crate::relief_image::PinceauCalque,
        centre: P2,
        rayon_m: f64,
        force: f64,
        cible: f64,
    ) -> Result<(), String> {
        use crate::relief_image::{part_coloree, peindre};
        if !(rayon_m.is_finite() && (0.5..=5000.0).contains(&rayon_m))
            || !(0.0..=1.0).contains(&force)
            || !(0.0..=1.0).contains(&cible)
            || !(centre[0].is_finite() && centre[1].is_finite())
        {
            return Err("pinceau de calque : rayon (0,5 à 5 000 m), force et gris (0 à 1) invalides".into());
        }
        let reference = self
            .references
            .references
            .get(&id)
            .ok_or("calque de référence introuvable")?
            .clone();
        let avant = self
            .images_references
            .get(&id)
            .ok_or("image du calque absente")?
            .clone();
        let mut etape = self.trait_en_cours.take().unwrap_or_else(|| Etape {
            libelle: "Peindre un calque de relief".into(),
            ..Default::default()
        });
        if !etape.images.contains_key(&id) {
            // Début du geste sur ce calque : on vérifie une fois qu'il est bien en niveaux de gris.
            if part_coloree(&avant) > 0.05 {
                self.trait_en_cours = Some(etape);
                return Err(format!(
                    "« {} » est en couleurs : le pinceau ne retouche qu'une carte de relief en niveaux de gris",
                    reference.nom
                ));
            }
            etape.images.insert(id, avant);
        }
        let image = self
            .images_references
            .get_mut(&id)
            .ok_or("image du calque absente")?;
        let (l, h) = (image.largeur as usize, image.hauteur as usize);
        peindre(
            std::sync::Arc::make_mut(&mut image.rgba).as_mut_slice(),
            l,
            h,
            reference.vers_image(centre),
            rayon_m / reference.m_par_px,
            mode,
            force,
            cible,
        );
        self.revisions.references += 1;
        *self.versions_images.entry(id).or_default() += 1;
        self.trait_en_cours = Some(etape);
        Ok(())
    }

    /// Calques valides et images présentes, aux bonnes dimensions.
    fn valider_references(&self) -> Result<(), String> {
        self.references
            .valider(&self.manifeste)
            .map_err(|e| format!("calques de référence : {e}"))?;
        for (id, r) in &self.references.references {
            match self.images_references.get(id) {
                Some(i) if i.largeur == r.largeur_px && i.hauteur == r.hauteur_px => {}
                _ => return Err(format!("calque {id} : image absente ou de mauvaise taille")),
            }
        }
        Ok(())
    }

    /// Importe une image PNG (non fiable) comme calque de référence. Elle couvre d'abord la largeur de la carte, coin
    /// haut gauche sur celui de la carte, à moitié transparente ; on la cale ensuite (`modifier_reference`).
    pub fn importer_reference(&mut self, nom: &str, octets_png: &[u8]) -> Result<Id, String> {
        let image = references::decoder_png(octets_png)?;
        let (a, b) = self.manifeste.bornes();
        let id = Id::nouveau();
        let reference = Reference {
            nom: nom.trim().to_owned(),
            largeur_px: image.largeur,
            hauteur_px: image.hauteur,
            coin: a,
            m_par_px: ((b[0] - a[0]) / f64::from(image.largeur))
                .clamp(references::ECHELLE_M_PAR_PX.0, references::ECHELLE_M_PAR_PX.1),
            rotation_deg: 0.0,
            opacite: 0.5,
            visible: true,
        };
        self.images_references.insert(id, image);
        let r = self.modifier(&format!("Calque de référence : {}", nom.trim()), |tx| {
            tx.references().references.insert(id, reference);
            Ok(id)
        });
        if r.is_err() {
            self.images_references.remove(&id);
        }
        r
    }

    /// Modifie le placement ou l'affichage d'un calque (une étape d'historique).
    pub fn modifier_reference(
        &mut self,
        id: Id,
        libelle: &str,
        f: impl FnOnce(&mut Reference) -> Result<(), String>,
    ) -> Result<(), String> {
        self.modifier(libelle, |tx| {
            let r = tx
                .references()
                .references
                .get_mut(&id)
                .ok_or("calque de référence introuvable")?;
            f(r)
        })
    }

    /// Retire un calque (annulable : l'image reste en mémoire).
    pub fn retirer_reference(&mut self, id: Id) -> Result<(), String> {
        self.modifier("Retirer un calque de référence", |tx| {
            tx.references()
                .references
                .remove(&id)
                .map(|_| ())
                .ok_or_else(|| "calque de référence introuvable".to_owned())
        })
    }

    /// Fait (re)pousser les bâtiments d'un quartier. Les bâtiments manuels ou verrouillés ne sont jamais touchés.
    pub fn lotir(&mut self, id: Id) -> Result<usize, String> {
        let Some((surface, famille, densite, graine)) = self.cible_lotissement(id) else {
            return Err("quartier introuvable ou îlot trop petit".into());
        };
        if !famille.constructible() {
            return Err(format!("{} : rien ne pousse ici", famille.nom()));
        }
        let Some(gabarit) = self.manifeste.gabarits.get(famille, densite).copied() else {
            return Err("gabarit manquant".into());
        };
        let mut obstacles = self.derive().geo.polygones_emprise();
        let a_remplacer: Vec<Id> = self
            .batiments
            .iter()
            .filter(|(_, b)| b.affectation == Some(id) && b.origine == Origine::Genere && !b.verrou)
            .map(|(i, _)| *i)
            .collect();
        obstacles.extend(
            self.batiments
                .iter()
                .filter(|(i, _)| !a_remplacer.contains(i))
                .map(|(_, b)| b.empreinte.clone()),
        );
        let blocs = lotissement::lotir(&surface, &gabarit, graine, &obstacles);
        let n = blocs.len();
        self.modifier(&format!("Lotir : {} {}", famille.nom(), densite.nom()), |tx| {
            for i in &a_remplacer {
                tx.retirer_batiment(*i);
            }
            for (empreinte, niveaux) in blocs {
                tx.poser_batiment(
                    Id::nouveau(),
                    Batiment {
                        empreinte,
                        niveaux,
                        hauteur_niveau_m: gabarit.hauteur_niveau_m,
                        famille,
                        origine: Origine::Genere,
                        verrou: false,
                        affectation: Some(id),
                        modele: None,
                        decalage_y_m: 0.0,
                        fondation: None,
                    },
                );
            }
            Ok(n)
        })
    }

    /// Lotit tous les quartiers constructibles.
    pub fn lotir_tout(&mut self) -> Result<usize, String> {
        let ids: Vec<Id> = self
            .quartiers
            .affectations
            .iter()
            .filter(|(_, a)| a.famille.constructible())
            .map(|(i, _)| *i)
            .chain(
                self.quartiers
                    .zones
                    .iter()
                    .filter(|(_, z)| z.famille.constructible())
                    .map(|(i, _)| *i),
            )
            .collect();
        let mut total = 0;
        for id in ids {
            total += self.lotir(id).unwrap_or(0);
        }
        Ok(total)
    }

    /// Déplace des bâtiments (ils deviennent manuels). Les verrouillés ne bougent pas.
    pub fn deplacer_batiments(&mut self, ids: &[Id], delta: P2) -> Result<usize, String> {
        self.transformer_batiments(ids, &Transformation::deplacement(delta))
    }

    /// Applique une transformation (gizmo, inspecteur) à des bâtiments, en une étape d'historique. Ils deviennent
    /// manuels ; les verrouillés ne bougent pas ; une inclinaison seule ne touche que les bâtiments modélisés (un
    /// bloc ne s'incline pas). Refusé en entier si un bâtiment sortirait de la carte. Rend le nombre de bâtiments
    /// modifiés.
    pub fn transformer_batiments(&mut self, ids: &[Id], t: &Transformation) -> Result<usize, String> {
        let libelle = if t.cap_deg != 0.0 {
            "Tourner des bâtiments"
        } else if t.tangage_deg != 0.0 || t.roulis_deg != 0.0 {
            "Incliner des bâtiments"
        } else if t.dy_m != 0.0 && t.delta == [0.0, 0.0] {
            "Monter / descendre des bâtiments"
        } else {
            "Déplacer des bâtiments"
        };
        self.modifier(libelle, |tx| {
            let mut n = 0;
            for id in ids {
                if let Some(b) = tx.batiment(*id)
                    && !b.verrou
                    && !(t.inclinaison_seule() && b.modele.is_none())
                {
                    b.transformer(t);
                    b.origine = Origine::Manuel;
                    n += 1;
                }
            }
            Ok(n)
        })
    }

    /// Pose un objet de décor de la bibliothèque. Renvoie son identifiant.
    pub fn poser_objet(&mut self, modele: &str, position: P2, cap_deg: f64) -> Result<Id, String> {
        self.modifier("Poser un objet", |tx| {
            let id = Id::nouveau();
            tx.poser_objet(id, ObjetDecor::nouveau(modele, position, cap_deg));
            Ok(id)
        })
    }

    /// Transforme des objets de décor (les verrouillés ne bougent pas). Renvoie le nombre d'objets transformés.
    pub fn transformer_objets(&mut self, ids: &[Id], t: &Transformation) -> Result<usize, String> {
        let libelle = if t.cap_deg != 0.0 {
            "Tourner des objets"
        } else if t.tangage_deg != 0.0 || t.roulis_deg != 0.0 {
            "Incliner des objets"
        } else if t.dy_m != 0.0 && t.delta == [0.0, 0.0] {
            "Monter / descendre des objets"
        } else {
            "Déplacer des objets"
        };
        self.modifier(libelle, |tx| {
            let mut n = 0;
            for id in ids {
                if let Some(o) = tx.objet(*id)
                    && !o.verrou
                {
                    o.transformer(t);
                    n += 1;
                }
            }
            Ok(n)
        })
    }

    /// Règle l'échelle d'objets de décor (bornée).
    pub fn mettre_a_l_echelle(&mut self, ids: &[Id], echelle: f64) -> Result<usize, String> {
        let e = echelle.clamp(crate::decor::ECHELLE.0, crate::decor::ECHELLE.1);
        self.modifier("Échelle d'objets", |tx| {
            let mut n = 0;
            for id in ids {
                if let Some(o) = tx.objet(*id)
                    && !o.verrou
                {
                    o.echelle = e;
                    n += 1;
                }
            }
            Ok(n)
        })
    }

    /// Supprime des objets de décor (pas les verrouillés). Renvoie le nombre d'objets supprimés.
    pub fn supprimer_objets(&mut self, ids: &[Id]) -> Result<usize, String> {
        self.modifier("Supprimer des objets", |tx| {
            let mut n = 0;
            for id in ids {
                if tx.carte().decor.get(id).is_some_and(|o| !o.verrou) {
                    tx.retirer_objet(*id);
                    n += 1;
                }
            }
            Ok(n)
        })
    }

    /// Verrouille ou déverrouille des objets de décor.
    pub fn verrouiller_objets(&mut self, ids: &[Id], verrou: bool) -> Result<usize, String> {
        self.modifier(if verrou { "Verrouiller" } else { "Déverrouiller" }, |tx| {
            let mut n = 0;
            for id in ids {
                if let Some(o) = tx.objet(*id) {
                    o.verrou = verrou;
                    n += 1;
                }
            }
            Ok(n)
        })
    }

    /// Met des objets de décor à la même altitude absolue `altitude_m` (m) : le décalage vertical de chacun compense
    /// le terrain sous lui (une dalle sur une pente reste horizontale avec ses voisines). Les verrouillés ne bougent
    /// pas. Renvoie le nombre d'objets mis à niveau et, parmi eux, ceux dont le décalage a été borné à
    /// ± [`crate::decor::DECALAGE_Y_MAX_M`] (terrain trop loin de l'altitude visée : ils n'y sont pas).
    pub fn niveler_objets(&mut self, ids: &[Id], altitude_m: f64) -> Result<(usize, usize), String> {
        if !altitude_m.is_finite() {
            return Err("altitude invalide".into());
        }
        let max = crate::decor::DECALAGE_Y_MAX_M;
        let sols: Vec<(Id, f64)> = {
            let positions: Vec<(Id, P2)> = ids
                .iter()
                .filter_map(|id| self.decor.get(id).map(|o| (*id, o.position)))
                .collect();
            let terrain = &self.derive().terrain;
            positions
                .into_iter()
                .map(|(id, p)| (id, terrain.hauteur(p)))
                .collect()
        };
        self.modifier("Mettre à niveau des objets", |tx| {
            let (mut n, mut bornes) = (0, 0);
            for (id, sol) in &sols {
                if let Some(o) = tx.objet(*id)
                    && !o.verrou
                {
                    let voulu = altitude_m - sol;
                    o.decalage_y_m = voulu.clamp(-max, max);
                    if o.decalage_y_m != voulu {
                        bornes += 1;
                    }
                    n += 1;
                }
            }
            Ok((n, bornes))
        })
    }

    /// Ajoute (`Some`) ou retire (`None`) la fondation des bâtiments `ids`, en une seule étape d'historique (un
    /// Ctrl+Z annule tout). Les bâtiments verrouillés, absents ou déjà dans l'état voulu ne changent pas. Rend le
    /// nombre de bâtiments modifiés ; 0 : aucune étape d'historique.
    pub fn fonder_batiments(
        &mut self,
        ids: &[Id],
        fondation: Option<crate::batiments::Fondation>,
    ) -> Result<usize, String> {
        if let Some(f) = &fondation {
            f.valider()?;
        }
        let a_changer: Vec<Id> = ids
            .iter()
            .copied()
            .filter(|id| {
                self.batiments
                    .get(id)
                    .is_some_and(|b| !b.verrou && b.fondation != fondation)
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if a_changer.is_empty() {
            return Ok(0);
        }
        let libelle = if fondation.is_some() {
            "Ajouter une fondation"
        } else {
            "Retirer la fondation"
        };
        self.modifier(libelle, |tx| {
            for id in &a_changer {
                if let Some(b) = tx.batiment(*id) {
                    b.fondation = fondation;
                }
            }
            Ok(a_changer.len())
        })
    }

    /// Donne le genre `genre` (jupe ou talus) à la fondation des bâtiments `ids`, en une seule étape d'historique
    /// (F5 b : un Ctrl+Z annule tout). Talus : pente par défaut
    /// ([`crate::batiments::PENTE_TALUS_DEFAUT_DEG`]) ; jupe : aucune pente. Escaliers et rampes sont gardés. Les
    /// bâtiments verrouillés, absents, sans fondation ou déjà de ce genre ne changent pas. Rend le nombre de
    /// bâtiments modifiés ; 0 : aucune étape d'historique.
    pub fn changer_genre_fondation(
        &mut self,
        ids: &[Id],
        genre: crate::batiments::GenreFondation,
    ) -> Result<usize, String> {
        let a_changer: Vec<(Id, crate::batiments::Fondation)> = ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|id| {
                let b = self.batiments.get(&id)?;
                let f = b.fondation.filter(|f| !b.verrou && f.genre != genre)?;
                Some((
                    id,
                    crate::batiments::Fondation {
                        genre,
                        pente_deg: None,
                        ..f
                    },
                ))
            })
            .collect();
        if a_changer.is_empty() {
            return Ok(0);
        }
        for (_, f) in &a_changer {
            f.valider()?;
        }
        let libelle = match genre {
            crate::batiments::GenreFondation::Jupe => "Fondation en jupe",
            crate::batiments::GenreFondation::Talus => "Fondation en talus",
        };
        self.modifier(libelle, |tx| {
            for (id, f) in &a_changer {
                if let Some(b) = tx.batiment(*id) {
                    b.fondation = Some(*f);
                }
            }
            Ok(a_changer.len())
        })
    }

    /// Pose un bâtiment modélisé de la fiche `fiche`, centré sur `centre`, orienté de `cap_deg`, avec la fondation
    /// `fondation` (l'éditeur pose une jupe par défaut). Il est manuel.
    pub fn poser_modele(
        &mut self,
        fiche: &crate::catalogue::Fiche,
        centre: P2,
        cap_deg: f64,
        fondation: Option<crate::batiments::Fondation>,
    ) -> Result<Id, String> {
        let mut b = fiche.batiment(centre, cap_deg);
        b.fondation = fondation;
        let id = Id::nouveau();
        self.modifier(&format!("Poser « {} »", fiche.nom), |tx| {
            tx.poser_batiment(id, b);
            Ok(id)
        })
    }

    /// Bâtiments qui empiètent sur une route ou un carrefour.
    pub fn conflits(&mut self) -> Vec<Id> {
        let emprises = self.derive().geo.polygones_emprise();
        let index = crate::grille::Grille::de_polygones(&emprises, 64.0);
        self.batiments
            .iter()
            .filter(|(_, b)| {
                let r = polygone::reduit(&b.empreinte, 0.05);
                index
                    .proches(&crate::grille::boite(&r))
                    .into_iter()
                    .any(|i| polygone::se_chevauchent(&r, &emprises[i as usize]))
            })
            .map(|(i, _)| *i)
            .collect()
    }
}

/// Graine d'un biome peint, tirée de son identifiant (FNV-1a puis mélange) : la même carte donne les mêmes plantes.
fn graine_biome(id: &str) -> u64 {
    mcf_vegetation::hachage::melanger(id.bytes().fold(0xcbf2_9ce4_8422_2325, |h, o| {
        (h ^ u64::from(o)).wrapping_mul(0x100_0000_01b3)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Étape de test : `blocs` blocs de relief de 32 × 32 échantillons (4 Kio chacun).
    fn etape_relief(libelle: &str, blocs: usize) -> Etape {
        let mut e = Etape {
            libelle: libelle.into(),
            ..Default::default()
        };
        for k in 0..blocs {
            e.relief.insert((k, 0), vec![0.0; BLOC * BLOC]);
        }
        e
    }

    #[test]
    fn historique_borne_en_octets_garde_la_derniere_etape() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 1024.0)).expect("carte");
        let bloc = BLOC * BLOC * size_of::<f32>();
        // Budget de 10 blocs, étapes de 4 blocs : deux tiennent, pas trois.
        let budget = 10 * bloc;
        for k in 0..5 {
            c.empiler_borne(etape_relief(&format!("geste {k}"), 4), budget);
        }
        let b = c.bilan_historique();
        assert_eq!(b.passe, 2, "{b:?}");
        assert_eq!(b.octets, 8 * bloc, "{b:?}");
        assert_eq!(
            c.historique().0,
            ["geste 3", "geste 4"],
            "les plus anciennes partent"
        );
        // Une seule étape plus grosse que le budget reste annulable.
        c.empiler_borne(etape_relief("énorme", 11), budget);
        assert_eq!(c.historique().0, ["énorme"]);
        assert_eq!(c.bilan_historique().octets, 11 * bloc);
    }

    #[test]
    fn historique_borne_en_etapes() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 1024.0)).expect("carte");
        for k in 0..HISTORIQUE_MAX + 7 {
            c.empiler(etape_relief(&format!("geste {k}"), 1));
        }
        let b = c.bilan_historique();
        assert_eq!((b.passe, b.futur), (HISTORIQUE_MAX, 0));
        assert_eq!(b.octets, HISTORIQUE_MAX * BLOC * BLOC * size_of::<f32>());
        assert_eq!(c.historique().0[0], "geste 7");
    }

    fn quartier() -> Carte {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 1024.0)).expect("carte");
        for k in [-100.0, 0.0, 100.0] {
            c.tracer_route(ClasseRoute::Rue, &[[-100.0, k], [100.0, k]], 2.0)
                .expect("h");
            c.tracer_route(ClasseRoute::Rue, &[[k, -100.0], [k, 100.0]], 2.0)
                .expect("v");
        }
        c
    }

    /// Calque synthétique de 256 × 256 pixels à 2 m : mer à gauche (x < 64), ville rose, route jaune horizontale.
    fn carte_avec_calque() -> (Carte, Id) {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        let n = 256u32;
        let mut rgba = Vec::new();
        for y in 0..n {
            for x in 0..n {
                let p: [u8; 3] = if x < 64 {
                    [60, 130, 200]
                } else if (150..220).contains(&x) && (30..100).contains(&y) {
                    [235, 150, 140]
                } else if (160..=163).contains(&y) {
                    [240, 200, 40]
                } else {
                    [150, 200, 110]
                };
                rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        let png = references::encoder_png(&ImageRgba {
            largeur: n,
            hauteur: n,
            rgba: std::sync::Arc::new(rgba),
        })
        .expect("png");
        let id = c.importer_reference("plan", &png).expect("import");
        (c, id)
    }

    fn analyser(c: &Carte, id: Id, sorte: releve::Sorte, px: f64, py: f64) -> Vec<releve::Proposition> {
        let r = &c.references.references[&id];
        let g = releve::Grille::preparer(&c.images_references[&id], r, &c.manifeste).expect("grille");
        let mut reglages = sorte.reglages();
        reglages.aire_min_m2 = 100.0;
        g.analyser(sorte, r.vers_carte(px, py), &reglages)
            .expect("analyse")
    }

    #[test]
    fn releve_eau_creuse_le_relief_et_s_annule() {
        let (mut c, id) = carte_avec_calque();
        assert_eq!(c.references.references[&id].m_par_px, 2.0);
        let props = analyser(&c, id, releve::Sorte::Eau, 10.0, 10.0);
        let releve::Proposition::Eau(eau) = &props[0] else {
            panic!("{props:?}")
        };
        let (dans, loin_dans, sec) = ([-200.0, 0.0], [-250.0, 0.0], [0.0, 0.0]);
        let n = c.creuser_eau(eau, -1.0, 6.0, 20.0).expect("creuser");
        assert!(n > 0);
        assert_eq!(c.manifeste.niveau_eau_m, Some(-1.0));
        assert!(c.relief.hauteur(dans) < -1.0);
        assert!(
            (c.relief.hauteur(loin_dans) + 7.0).abs() < 0.01,
            "{}",
            c.relief.hauteur(loin_dans)
        );
        assert_eq!(c.relief.hauteur(sec), 0.0, "la terre n'est pas touchée");
        assert_eq!(c.annuler().as_deref(), Some("Relevé : plan d'eau"));
        assert_eq!(c.manifeste.niveau_eau_m, None);
        assert_eq!(c.relief.hauteur(dans), 0.0);
        assert!(c.creuser_eau(eau, 1e6, 6.0, 20.0).is_err());
    }

    #[test]
    fn relief_depuis_un_calque_en_niveaux_de_gris() {
        // Carte de 512 m (−64 à 448 m) ; image 4 × 1 étirée sur toute la largeur : noir, gris, blanc, transparent.
        let mut c = Carte::nouvelle(Manifeste::nouveau("relief", 512.0)).expect("carte");
        let px = |g: u8, a: u8| [g, g, g, a];
        let image = ImageRgba {
            largeur: 4,
            hauteur: 1,
            rgba: std::sync::Arc::new(
                [px(0, 255), px(128, 255), px(255, 255), px(0, 0)]
                    .into_iter()
                    .flatten()
                    .collect(),
            ),
        };
        let id = c
            .importer_reference("relief", &references::encoder_png(&image).expect("png"))
            .expect("import");
        // 128 m par pixel : centres des pixels à x = −192, −64, 64 et 192 m, image haute de 128 m (z de −256 à −128).
        let (noir, gris, blanc, trou) = ([-192.0, -192.0], [-64.0, -192.0], [64.0, -192.0], [192.0, -192.0]);
        let n = c
            .relief_depuis_reference(id, 0.0, 400.0, 0.0, &Default::default())
            .expect("relief");
        assert!(n > 0);
        assert_eq!(c.relief.hauteur(noir), 0.0);
        assert!((c.relief.hauteur(gris) - 400.0 * 128.0 / 255.0).abs() < 0.01);
        assert_eq!(c.relief.hauteur(blanc), 400.0);
        assert_eq!(c.relief.hauteur(trou), 0.0, "pixel transparent : relief intact");
        assert_eq!(
            c.relief.hauteur([0.0, 100.0]),
            0.0,
            "hors de l'image : relief intact"
        );
        assert_eq!(c.annuler().as_deref(), Some("Relief depuis un calque"));
        assert_eq!(c.relief.hauteur(blanc), 0.0);
        // Bornes : hors de la plage de la carte, ou noir au-dessus du blanc.
        assert!(
            c.relief_depuis_reference(id, 0.0, 1000.0, 0.0, &Default::default())
                .is_err()
        );
        assert!(
            c.relief_depuis_reference(id, 300.0, 100.0, 0.0, &Default::default())
                .is_err()
        );
        assert!(
            c.relief_depuis_reference(id, 0.0, 400.0, f64::NAN, &Default::default())
                .is_err()
        );
    }

    #[test]
    fn peindre_un_calque_de_relief_s_annule_d_un_geste() {
        use crate::relief_image::PinceauCalque;
        let mut c = Carte::nouvelle(Manifeste::nouveau("peinture", 512.0)).expect("carte");
        let gris = ImageRgba {
            largeur: 8,
            hauteur: 8,
            rgba: std::sync::Arc::new(vec![100; 8 * 8 * 4]),
        };
        let id = c
            .importer_reference("relief", &references::encoder_png(&gris).expect("png"))
            .expect("import");
        let avant = c.images_references[&id].clone();
        // 64 m par pixel ; deux coups du même geste au centre de la carte.
        for _ in 0..2 {
            c.peindre_reference(id, PinceauCalque::Eclaircir, [0.0, 0.0], 100.0, 0.5, 0.0)
                .expect("coup");
        }
        c.fin_trait();
        assert_ne!(c.images_references[&id], avant);
        assert!(c.sale.images.contains(&id), "image à réécrire à l'enregistrement");
        assert_eq!(c.annuler().as_deref(), Some("Peindre un calque de relief"));
        assert_eq!(
            c.images_references[&id], avant,
            "un seul geste, une seule annulation"
        );
        assert_eq!(c.refaire().as_deref(), Some("Peindre un calque de relief"));
        assert_ne!(c.images_references[&id], avant);
        // Un calque en couleurs est refusé.
        let couleurs = ImageRgba {
            largeur: 2,
            hauteur: 1,
            rgba: std::sync::Arc::new(vec![184, 217, 155, 255, 64, 150, 220, 255]),
        };
        let id2 = c
            .importer_reference("couleurs", &references::encoder_png(&couleurs).expect("png"))
            .expect("import");
        assert!(
            c.peindre_reference(id2, PinceauCalque::Eclaircir, [0.0, 0.0], 100.0, 0.5, 0.0)
                .is_err()
        );
        assert!(
            c.peindre_reference(id, PinceauCalque::Eclaircir, [0.0, 0.0], f64::NAN, 0.5, 0.0)
                .is_err()
        );
    }

    #[test]
    fn releve_zone_et_route_acceptees_par_la_carte() {
        let (mut c, id) = carte_avec_calque();
        let zones = analyser(&c, id, releve::Sorte::Zone, 180.0, 60.0);
        let releve::Proposition::Zone { polygone, .. } = &zones[0] else {
            panic!("{zones:?}")
        };
        c.ajouter_zone(
            releve::borner(polygone, &c.manifeste),
            Famille::Residentiel,
            Densite::Moyenne,
        )
        .expect("zone acceptée");
        let routes = analyser(&c, id, releve::Sorte::Routes, 128.0, 161.5);
        assert_eq!(routes.len(), 1, "{routes:?}");
        let releve::Proposition::Route { trace, .. } = &routes[0] else {
            panic!()
        };
        let ids = c
            .tracer_route(ClasseRoute::Route, &releve::borner(trace, &c.manifeste), 4.0)
            .expect("route acceptée");
        assert!(!ids.is_empty());
    }

    /// Les dérivés repris après une retouche (réseau, relief, annulation) sont exactement ceux d'un calcul complet,
    /// et seule une partie du terrain est refaite.
    /// Fondations (F2 b) : poser, déplacer, retirer un bâtiment avec fondation refait seulement les blocs de son
    /// déblai, et le terrain final reste identique au calcul complet, au bit près.
    #[test]
    fn deblais_incrementaux_identiques() {
        let mut c = quartier();
        // Une butte : un côté amont pour le déblai.
        c.pinceau(Pinceau::Lever, [-150.0, 150.0], 80.0, 12.0, 0.0);
        c.fin_trait();
        c.derive();
        let total = {
            let t = &c.derive().terrain;
            t.nx.div_ceil(relief::BLOC_TERRAIN) * t.nz.div_ceil(relief::BLOC_TERRAIN)
        };
        let verifier = |c: &mut Carte, quoi: &str, blocs_attendus: bool| {
            let partiel = c.derive().clone();
            let complet = c.derive_complet();
            assert_eq!(partiel.assises, complet.assises, "{quoi} : assises");
            let ecart = partiel
                .terrain
                .h
                .iter()
                .zip(&complet.terrain.h)
                .filter(|(a, b)| a.to_bits() != b.to_bits())
                .count();
            assert_eq!(
                ecart, 0,
                "{quoi} : {ecart} échantillon(s) de terrain différent(s)"
            );
            let n = partiel.maj_terrain.blocs.as_ref().map(BTreeSet::len);
            if blocs_attendus {
                assert!(
                    n.is_some_and(|n| n > 0 && n < total),
                    "{quoi} : {n:?} bloc(s) refait(s) sur {total}"
                );
            } else {
                assert_eq!(n, Some(0), "{quoi}");
            }
        };
        let batiment = |fondation: Option<crate::batiments::Fondation>| Batiment {
            empreinte: vec![[-160.0, 130.0], [-140.0, 130.0], [-140.0, 142.0], [-160.0, 142.0]],
            niveaux: 2,
            hauteur_niveau_m: 3.0,
            famille: Famille::Residentiel,
            origine: Origine::Manuel,
            verrou: false,
            affectation: None,
            modele: None,
            decalage_y_m: 0.0,
            fondation,
        };
        let (sans, avec) = (Id::nouveau(), Id::nouveau());
        c.modifier("poser sans fondation", |tx| {
            tx.poser_batiment(sans, batiment(None));
            Ok(())
        })
        .expect("pose");
        verifier(&mut c, "bâtiment sans fondation", false);
        assert!(c.derive().assises.is_empty());
        let source_avant = c.relief.h.clone();
        c.modifier("poser avec fondation", |tx| {
            tx.poser_batiment(avec, batiment(Some(crate::batiments::Fondation::JUPE)));
            Ok(())
        })
        .expect("pose");
        verifier(&mut c, "bâtiment avec fondation posé", true);
        assert_eq!(
            c.relief.h, source_avant,
            "le déblai ne touche pas le relief source"
        );
        let creuses = {
            let d = c.derive();
            d.terrain
                .h
                .iter()
                .zip(&source_avant)
                .filter(|(t, s)| t < s)
                .count()
        };
        assert!(creuses > 0, "aucun échantillon creusé sous le bâtiment");
        c.deplacer_batiments(&[avec], [40.0, -25.0]).expect("déplacement");
        verifier(&mut c, "bâtiment avec fondation déplacé", true);
        c.pinceau(Pinceau::Lever, [-110.0, 110.0], 15.0, 3.0, 0.0);
        verifier(&mut c, "relief retouché sous le bâtiment", true);
        c.fin_trait();
        c.modifier("retirer", |tx| {
            tx.retirer_batiment(avec);
            Ok(())
        })
        .expect("retrait");
        verifier(&mut c, "bâtiment avec fondation retiré", true);
        c.annuler();
        verifier(&mut c, "retrait annulé", true);
        c.annuler();
        verifier(&mut c, "trait annulé", true);
    }

    /// Couloirs des rampes amont (F4 b) : les fixer, les changer, les retirer (rampes: false) refait seulement les
    /// blocs touchés, et le terrain final reste identique au calcul complet, au bit près. Mêmes couloirs : rien.
    #[test]
    fn couloirs_incrementaux_identiques() {
        let mut c = quartier();
        c.pinceau(Pinceau::Lever, [-150.0, 150.0], 80.0, 12.0, 0.0);
        c.fin_trait();
        let total = {
            let t = &c.derive().terrain;
            t.nx.div_ceil(relief::BLOC_TERRAIN) * t.nz.div_ceil(relief::BLOC_TERRAIN)
        };
        let verifier = |c: &mut Carte, quoi: &str, blocs_attendus: bool| {
            let partiel = c.derive().clone();
            let complet = c.derive_complet();
            assert_eq!(partiel.couloirs, complet.couloirs, "{quoi} : couloirs");
            let ecart = partiel
                .terrain
                .h
                .iter()
                .zip(&complet.terrain.h)
                .filter(|(a, b)| a.to_bits() != b.to_bits())
                .count();
            assert_eq!(
                ecart, 0,
                "{quoi} : {ecart} échantillon(s) de terrain différent(s)"
            );
            let n = partiel.maj_terrain.blocs.as_ref().map(BTreeSet::len);
            if blocs_attendus {
                assert!(
                    n.is_some_and(|n| n > 0 && n < total),
                    "{quoi} : {n:?} bloc(s) refait(s) sur {total}"
                );
            } else {
                assert_eq!(n, Some(0), "{quoi}");
            }
        };
        let batiment = |rampes: bool| Batiment {
            empreinte: vec![[-130.0, 130.0], [-110.0, 130.0], [-110.0, 142.0], [-130.0, 142.0]],
            niveaux: 2,
            hauteur_niveau_m: 3.0,
            famille: Famille::Residentiel,
            origine: Origine::Manuel,
            verrou: false,
            affectation: None,
            modele: None,
            decalage_y_m: 0.0,
            fondation: Some(crate::batiments::Fondation {
                rampes,
                ..crate::batiments::Fondation::JUPE
            }),
        };
        let id = Id::nouveau();
        c.modifier("poser", |tx| {
            tx.poser_batiment(id, batiment(true));
            Ok(())
        })
        .expect("pose");
        verifier(&mut c, "bâtiment posé", true);
        let y0 = c.derive().assises[&id].y0;
        // Façade ouest (x = −130), vers la butte.
        let couloir = |z: f64| CouloirRampe {
            depart: [-130.0, z],
            n: [-1.0, 0.0],
            demi_largeur: 1.75,
            longueur: 8.0,
            seuil: y0,
            pente: 0.12,
            coupee: false,
        };
        let version = c.derive().version_couloirs;
        c.fixer_couloirs(BTreeMap::from([(id, vec![couloir(134.0)])]));
        verifier(&mut c, "couloir fixé", true);
        assert_eq!(c.derive().couloirs[&id], vec![couloir(134.0)]);
        assert_eq!(c.derive().version_couloirs, version + 1);
        // Mêmes couloirs : aucune version nouvelle, aucun recalcul (le terrain garde sa version).
        let terrain_avant = c.version_terrain();
        c.fixer_couloirs(BTreeMap::from([(id, vec![couloir(134.0)])]));
        assert_eq!(c.derive().version_couloirs, version + 1);
        assert_eq!(
            c.version_terrain(),
            terrain_avant,
            "mêmes couloirs : terrain inchangé"
        );
        c.fixer_couloirs(BTreeMap::from([(id, vec![couloir(138.0), couloir(134.0)])]));
        verifier(&mut c, "couloir ajouté", true);
        c.modifier("sans rampes", |tx| {
            tx.poser_batiment(id, batiment(false));
            Ok(())
        })
        .expect("rampes retirées");
        verifier(&mut c, "rampes: false", true);
        assert!(
            c.derive().couloirs.is_empty(),
            "rampes: false : aucun couloir creusé"
        );
        c.annuler();
        verifier(&mut c, "rampes remises", true);
        assert_eq!(c.derive().couloirs[&id].len(), 2);
        c.fixer_couloirs(BTreeMap::from([(id, Vec::new())]));
        verifier(&mut c, "couloirs retirés", true);
        assert!(c.couloirs().is_empty());
    }

    #[test]
    fn derives_incrementaux_identiques() {
        let mut c = quartier();
        c.pinceau(Pinceau::Naturel, [0.0, 0.0], 500.0, 25.0, 0.0);
        c.pinceau(Pinceau::Lever, [60.0, 40.0], 90.0, 18.0, 0.0);
        c.fin_trait();
        c.derive();
        let total = {
            let t = &c.derive().terrain;
            t.nx.div_ceil(relief::BLOC_TERRAIN) * t.nz.div_ceil(relief::BLOC_TERRAIN)
        };
        let verifier = |c: &mut Carte, quoi: &str, partiel_attendu: bool| {
            let partiel = c.derive().clone();
            let complet = c.derive_complet();
            assert_eq!(partiel.geo, complet.geo, "{quoi} : géométrie");
            assert_eq!(partiel.altitudes, complet.altitudes, "{quoi} : altitudes");
            assert_eq!(partiel.ilots, complet.ilots, "{quoi} : îlots");
            let ecart = partiel
                .terrain
                .h
                .iter()
                .zip(&complet.terrain.h)
                .filter(|(a, b)| a.to_bits() != b.to_bits())
                .count();
            assert_eq!(
                ecart, 0,
                "{quoi} : {ecart} échantillon(s) de terrain différent(s)"
            );
            if partiel_attendu {
                let n = partiel.maj_terrain.blocs.as_ref().map(|b| b.len());
                assert!(
                    n.is_some_and(|n| n > 0 && n < total),
                    "{quoi} : {n:?} bloc(s) refait(s) sur {total}"
                );
            }
        };
        let (id, p) = c
            .reseau
            .noeuds
            .iter()
            .map(|(i, n)| (*i, n.position))
            .next()
            .expect("nœud");
        c.modifier("déplacer", |tx| {
            let (r, m) = tx.reseau_et_manifeste();
            r.deplacer_noeud(id, [p[0] + 7.0, p[1] - 3.0], m);
            Ok(())
        })
        .expect("déplacement");
        verifier(&mut c, "nœud déplacé", false);
        assert!(
            c.derive()
                .maj_terrain
                .blocs
                .as_ref()
                .is_some_and(|b| b.is_empty())
        );
        c.pinceau(Pinceau::Lever, [0.0, 0.0], 30.0, 6.0, 0.0);
        verifier(&mut c, "coup de pinceau sur un carrefour", true);
        c.pinceau(Pinceau::Abaisser, [300.0, 300.0], 20.0, 4.0, 0.0);
        verifier(&mut c, "coup de pinceau loin des routes", true);
        c.fin_trait();
        verifier(&mut c, "fin du trait", false);
        c.annuler();
        verifier(&mut c, "trait annulé", true);
        c.annuler();
        verifier(&mut c, "déplacement annulé", false);
        c.refaire();
        verifier(&mut c, "déplacement refait", false);
        c.tracer_route(ClasseRoute::Route, &[[-300.0, 250.0], [250.0, 180.0]], 2.0)
            .expect("route");
        verifier(&mut c, "route tracée", false);
        c.annuler();
        verifier(&mut c, "route annulée", false);
        // Paysage : la rivière creuse le terrain final (pas le relief source), croise une rue (pont), une cascade
        // et une grotte refont seulement leurs blocs.
        let source_avant = c.relief.h.clone();
        let riv = c
            .tracer_riviere(&[[-400.0, -150.0], [0.0, -50.0], [400.0, 60.0]], 10.0, 2.0)
            .expect("rivière");
        verifier(&mut c, "rivière tracée", true);
        assert_eq!(c.relief.h, source_avant, "relief source intact");
        let (_, p) = &c.derive().rivieres[&riv];
        let (i, eau) = (p.axe.len() / 3, p.eau[p.axe.len() / 3]);
        let q = p.axe[i];
        let fond = c.derive().terrain.hauteur(q);
        let minimum = c.relief.hauteur(q) - 2.0 - paysage::BERGE_M;
        assert!(
            fond >= minimum - 0.1,
            "creusement borné : fond {fond}, minimum {minimum}"
        );
        assert!(
            fond <= (eau - 2.0).max(minimum) + 0.15,
            "lit ajusté sans éventrer le relief"
        );
        c.poser_cascade(riv, q, 5.0, 3.0).expect("cascade");
        verifier(&mut c, "cascade posée", true);
        assert!(!c.derive().rivieres[&riv].1.cascades.is_empty());
        c.pinceau(Pinceau::Lever, q, 25.0, 5.0, 0.0);
        c.fin_trait();
        verifier(&mut c, "relief retouché sous la rivière", true);
        c.creuser_grotte(
            &[[200.0, 300.0], [260.0, 330.0]],
            paysage::GenreSouterrain::Grotte,
            (6.0, 4.0),
            None,
        )
        .expect("grotte");
        verifier(&mut c, "grotte", true);
        c.annuler();
        c.annuler();
        c.annuler();
        c.annuler();
        verifier(&mut c, "paysage annulé", true);
        assert!(c.paysage.rivieres.is_empty() && c.paysage.grottes.is_empty());
        // Un affichage qui a sauté des versions refait l'union des zones, et rien s'il est à jour.
        let vu = c.version_terrain();
        c.pinceau(Pinceau::Abaisser, [-300.0, -300.0], 15.0, 2.0, 0.0);
        c.derive();
        c.pinceau(Pinceau::Abaisser, [300.0, 300.0], 15.0, 2.0, 0.0);
        c.derive();
        let z = c.rectangles_terrain(Some(vu)).expect("versions cumulées");
        let couvre = |p: P2| {
            z.iter()
                .any(|[a, b]| a[0] <= p[0] && p[0] <= b[0] && a[1] <= p[1] && p[1] <= b[1])
        };
        assert!(couvre([-300.0, -300.0]) && couvre([300.0, 300.0]), "{z:?}");
        assert_eq!(c.rectangles_terrain(Some(c.version_terrain())), Some(Vec::new()));
        assert_eq!(c.rectangles_terrain(None), None);
    }

    #[test]
    fn fondation_ajoutee_et_retiree_en_une_etape() {
        use crate::batiments::Fondation;
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        let bloc = |x: f64, verrou: bool, fondation: Option<Fondation>| Batiment {
            empreinte: crate::batiments::empreinte_rectangle([x, 0.0], 10.0, 8.0, 0.0),
            niveaux: 2,
            hauteur_niveau_m: 3.0,
            famille: Famille::Residentiel,
            origine: Origine::Manuel,
            verrou,
            affectation: None,
            modele: None,
            decalage_y_m: 0.0,
            fondation,
        };
        let (a, b, v, f) = (Id::nouveau(), Id::nouveau(), Id::nouveau(), Id::nouveau());
        c.modifier("pose", |tx| {
            tx.poser_batiment(a, bloc(-60.0, false, None));
            tx.poser_batiment(b, bloc(-30.0, false, None));
            tx.poser_batiment(v, bloc(0.0, true, None));
            tx.poser_batiment(f, bloc(30.0, false, Some(Fondation::JUPE)));
            Ok(())
        })
        .expect("pose");
        let passe = c.bilan_historique().passe;
        let ids = [a, b, v, f, Id::nouveau(), a];
        // Ajout : a et b seulement (v verrouillé, f déjà fondé, id absent, doublon ignoré).
        assert_eq!(c.fonder_batiments(&ids, Some(Fondation::JUPE)), Ok(2));
        assert_eq!(c.bilan_historique().passe, passe + 1, "une seule étape");
        assert_eq!(c.batiments[&a].fondation, Some(Fondation::JUPE));
        assert_eq!(c.batiments[&b].fondation, Some(Fondation::JUPE));
        assert_eq!(c.batiments[&v].fondation, None, "verrouillé : inchangé");
        // Rien à changer : aucune étape.
        assert_eq!(c.fonder_batiments(&ids, Some(Fondation::JUPE)), Ok(0));
        assert_eq!(c.bilan_historique().passe, passe + 1);
        // Un seul Ctrl+Z annule tout l'ajout.
        c.annuler();
        assert_eq!(c.batiments[&a].fondation, None);
        assert_eq!(c.batiments[&b].fondation, None);
        assert_eq!(c.batiments[&f].fondation, Some(Fondation::JUPE));
        // Retrait : a, b et f deviennent sans fondation ; un Ctrl+Z les rend.
        c.fonder_batiments(&[a, b], Some(Fondation::JUPE)).expect("ajout");
        assert_eq!(c.fonder_batiments(&[a, b, v, f], None), Ok(3));
        assert!(c.batiments.values().all(|x| x.fondation.is_none()));
        c.annuler();
        assert_eq!(c.batiments[&a].fondation, Some(Fondation::JUPE));
        assert_eq!(c.batiments[&f].fondation, Some(Fondation::JUPE));
        assert_eq!(c.batiments[&v].fondation, None);
        // Fondation invalide refusée, rien ne change.
        let jupe_fausse = Fondation {
            pente_deg: Some(1000.0),
            ..Fondation::JUPE
        };
        assert!(c.fonder_batiments(&[a], Some(jupe_fausse)).is_err());
        assert_eq!(c.batiments[&a].fondation, Some(Fondation::JUPE));
    }

    /// F5 b : choix « jupe / talus » en une seule étape d'historique, escaliers et rampes gardés.
    #[test]
    fn genre_de_fondation_change_en_une_etape() {
        use crate::batiments::{Fondation, GenreFondation, PENTE_TALUS_DEFAUT_DEG};
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        let bloc = |x: f64, verrou: bool, fondation: Option<Fondation>| Batiment {
            empreinte: crate::batiments::empreinte_rectangle([x, 0.0], 10.0, 8.0, 0.0),
            niveaux: 2,
            hauteur_niveau_m: 3.0,
            famille: Famille::Residentiel,
            origine: Origine::Manuel,
            verrou,
            affectation: None,
            modele: None,
            decalage_y_m: 0.0,
            fondation,
        };
        let sans_rampes = Fondation {
            rampes: false,
            ..Fondation::JUPE
        };
        let talus_30 = Fondation {
            genre: GenreFondation::Talus,
            pente_deg: Some(30.0),
            ..Fondation::JUPE
        };
        let (a, b, v, s, t) = (
            Id::nouveau(),
            Id::nouveau(),
            Id::nouveau(),
            Id::nouveau(),
            Id::nouveau(),
        );
        c.modifier("pose", |tx| {
            tx.poser_batiment(a, bloc(-80.0, false, Some(Fondation::JUPE)));
            tx.poser_batiment(b, bloc(-40.0, false, Some(sans_rampes)));
            tx.poser_batiment(v, bloc(0.0, true, Some(Fondation::JUPE)));
            tx.poser_batiment(s, bloc(40.0, false, None));
            tx.poser_batiment(t, bloc(80.0, false, Some(talus_30)));
            Ok(())
        })
        .expect("pose");
        let passe = c.bilan_historique().passe;
        let ids = [a, b, v, s, t, Id::nouveau(), a];
        // Talus : a et b (v verrouillé, s sans fondation, t déjà talus, id absent, doublon ignoré).
        assert_eq!(c.changer_genre_fondation(&ids, GenreFondation::Talus), Ok(2));
        assert_eq!(c.bilan_historique().passe, passe + 1, "une seule étape");
        let fa = c.batiments[&a].fondation.expect("a");
        assert_eq!(fa.genre, GenreFondation::Talus);
        assert_eq!(fa.pente_talus_deg(), Some(PENTE_TALUS_DEFAUT_DEG));
        let fb = c.batiments[&b].fondation.expect("b");
        assert_eq!(
            (fb.genre, fb.escaliers, fb.rampes),
            (GenreFondation::Talus, true, false),
            "rampes gardées"
        );
        assert_eq!(
            c.batiments[&v].fondation,
            Some(Fondation::JUPE),
            "verrouillé : inchangé"
        );
        assert_eq!(c.batiments[&s].fondation, None, "sans fondation : inchangé");
        assert_eq!(
            c.batiments[&t].fondation,
            Some(talus_30),
            "déjà talus : pente gardée"
        );
        // Rien à changer : aucune étape.
        assert_eq!(c.changer_genre_fondation(&ids, GenreFondation::Talus), Ok(0));
        assert_eq!(c.bilan_historique().passe, passe + 1);
        // Un Ctrl+Z annule tout, un Ctrl+Y refait tout.
        assert_eq!(c.annuler().as_deref(), Some("Fondation en talus"));
        assert_eq!(c.batiments[&a].fondation, Some(Fondation::JUPE));
        assert_eq!(c.batiments[&b].fondation, Some(sans_rampes));
        assert_eq!(c.refaire().as_deref(), Some("Fondation en talus"));
        assert_eq!(c.batiments[&a].fondation, Some(fa));
        assert_eq!(c.batiments[&b].fondation, Some(fb));
        // Retour en jupe : aucune pente (valide pour le format), t compris.
        assert_eq!(c.changer_genre_fondation(&[a, b, t], GenreFondation::Jupe), Ok(3));
        assert_eq!(c.batiments[&a].fondation, Some(Fondation::JUPE));
        assert_eq!(c.batiments[&b].fondation, Some(sans_rampes));
        assert_eq!(c.batiments[&t].fondation, Some(Fondation::JUPE));
        assert!(
            c.batiments
                .values()
                .filter_map(|x| x.fondation)
                .all(|f| f.valider().is_ok())
        );
    }

    #[test]
    fn verrou_et_fusion_des_routes_annulables_et_persistants() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("routes", 512.)).expect("carte");
        let mut ids = Vec::new();
        for z in [0., 100.] {
            for x in [-60., -20., 20.] {
                ids.extend(
                    c.tracer_route(ClasseRoute::Rue, &[[x, z], [x + 40., z]], 2.)
                        .expect("rue"),
                );
            }
        }
        let avant = c.reseau.clone();
        assert_eq!(c.verrouiller_routes(true), Ok(6));
        assert!(c.reseau.troncons.values().all(|t| t.verrou));
        assert_eq!(c.verrouiller_routes(true), Ok(0));
        assert_eq!(c.fusionner_troncons(None), Ok((0, None)));
        c.annuler();
        assert_eq!(c.reseau, avant);
        c.refaire();
        assert_eq!(c.verrouiller_routes(false), Ok(6));
        let garde = ids[..3].iter().min().copied();
        assert_eq!(c.fusionner_troncons(Some(ids[1])), Ok((2, garde)));
        assert_eq!(c.reseau.troncons.len(), 4);
        assert!(ids[3..].iter().all(|id| c.reseau.troncons.contains_key(id)));
        c.annuler();
        assert_eq!(c.reseau, avant);
        assert_eq!(c.fusionner_troncons(None), Ok((4, None)));
        assert_eq!(c.reseau.troncons.len(), 2);
        let apres = c.reseau.clone();
        c.annuler();
        assert_eq!(c.reseau, avant);
        assert_eq!(c.verrouiller_routes(false), Ok(0));
        c.refaire();
        assert_eq!(c.reseau, apres);
        c.verrouiller_routes(true).expect("verrouiller");
        let dossier = std::env::temp_dir().join(format!("mcf_routes_{}", Id::nouveau()));
        c.enregistrer(Some(&dossier)).expect("enregistrer");
        assert_eq!(Carte::ouvrir(&dossier).expect("ouvrir").reseau, c.reseau);
        let _ = std::fs::remove_dir_all(dossier);
    }

    /// E6 point 5 : renommer = champ du manifeste seulement, validé, une étape d'historique, enregistré, sans
    /// refaire les données dérivées ; chemins et caractères hors règle refusés sans rien changer.
    #[test]
    fn renommer_la_carte() {
        let mut c = quartier();
        let revision = c.revisions.manifeste;
        for piege in ["", "../autre", "a/b", "C:\\x", "Ma Carte", "été", &"a".repeat(65)] {
            assert!(c.renommer(piege).is_err(), "{piege:?} accepté");
            assert_eq!(c.manifeste.nom, "t");
        }
        assert_eq!(c.renommer("t"), Ok(false));
        assert_eq!(c.renommer("remember-this_life2"), Ok(true));
        assert_eq!(c.manifeste.nom, "remember-this_life2");
        assert!(c.sale.manifeste);
        assert_eq!(c.revisions.manifeste, revision, "aucun calcul dérivé refait");
        let dossier = std::env::temp_dir().join(format!("mcf_renommer_{}", Id::nouveau()));
        c.enregistrer(Some(&dossier)).expect("enregistrer");
        let relue = Carte::ouvrir(&dossier).expect("ouvrir");
        assert_eq!(relue.manifeste.nom, "remember-this_life2");
        assert_eq!(
            relue.dossier.as_deref(),
            Some(dossier.as_path()),
            "dossier inchangé"
        );
        let _ = std::fs::remove_dir_all(&dossier);
        assert_eq!(c.annuler().as_deref(), Some("Renommer la carte"));
        assert_eq!(c.manifeste.nom, "t");
        c.refaire();
        assert_eq!(c.manifeste.nom, "remember-this_life2");
    }

    #[test]
    fn annuler_refaire_le_reseau() {
        let mut c = quartier();
        let n = c.reseau.troncons.len();
        assert_eq!(c.annuler().as_deref(), Some("Tracer : Rue"));
        assert!(c.reseau.troncons.len() < n);
        c.refaire();
        assert_eq!(c.reseau.troncons.len(), n);
    }

    #[test]
    fn transaction_invalide_annulee() {
        let mut c = quartier();
        let avant = c.reseau.clone();
        let r = c.modifier("piège", |tx| {
            if let Some(n) = tx.reseau().noeuds.values_mut().next() {
                n.position = [1e9, 0.0];
            }
            Ok(())
        });
        assert!(r.is_err());
        assert_eq!(c.reseau, avant);
    }

    #[test]
    fn zone_libre_remodelee_annulable_et_bords_croises_refuses() {
        let mut c = quartier();
        let carre = vec![[10.0, 10.0], [60.0, 10.0], [60.0, 60.0], [10.0, 60.0]];
        let id = c
            .ajouter_zone(carre.clone(), Famille::Residentiel, Densite::Moyenne)
            .expect("zone");
        let mut plus_grand = carre.clone();
        plus_grand[2] = [80.0, 80.0];
        plus_grand.insert(1, [35.0, 0.0]);
        c.remodeler_zone(id, plus_grand).expect("remodeler");
        assert_eq!(c.quartiers.zones[&id].polygone.len(), 5);
        // Bords croisés, trop peu de sommets, hors carte : refusés, la zone ne change pas.
        let croise = vec![[10.0, 10.0], [60.0, 60.0], [60.0, 10.0], [10.0, 60.0]];
        assert!(c.remodeler_zone(id, croise).is_err());
        assert!(c.remodeler_zone(id, carre[..2].to_vec()).is_err());
        let mut dehors = carre.clone();
        dehors[0] = [-1e6, 0.0];
        assert!(c.remodeler_zone(id, dehors).is_err());
        assert_eq!(c.quartiers.zones[&id].polygone.len(), 5);
        c.annuler();
        assert_eq!(c.quartiers.zones[&id].polygone.len(), 4);
    }

    #[test]
    fn quartier_lotissement_et_travail_manuel() {
        let mut c = quartier();
        let a = c
            .affecter([50.0, 50.0], Famille::Residentiel, Densite::Moyenne)
            .expect("affecter");
        let n = c.lotir(a).expect("lotir");
        assert!(n >= 4);
        assert!(c.conflits().is_empty(), "un bâtiment généré empiète sur une rue");
        // Un bâtiment déplacé devient manuel et survit à une régénération.
        let un = *c.batiments.keys().next().expect("un bâtiment");
        c.deplacer_batiments(&[un], [0.5, 0.0]).expect("déplacer");
        c.lotir(a).expect("relotir");
        assert_eq!(c.batiments[&un].origine, Origine::Manuel);
        // Annuler la régénération remet l'état précédent.
        c.annuler();
        assert!(c.batiments.contains_key(&un));
    }

    #[test]
    fn trait_de_pinceau_une_seule_annulation() {
        let mut c = quartier();
        for k in 0..10 {
            c.pinceau(Pinceau::Lever, [k as f64 * 5.0, 0.0], 20.0, 1.0, 0.0);
        }
        c.fin_trait();
        assert!(c.relief.hauteur([20.0, 0.0]) > 1.0);
        c.annuler();
        assert_eq!(c.relief.hauteur([20.0, 0.0]), 0.0);
        assert!(!c.sale.relief.is_empty());
    }

    #[test]
    fn la_route_suit_le_relief() {
        let mut c = quartier();
        c.pinceau(Pinceau::Lever, [-30.0, 50.0], 80.0, 10.0, 0.0);
        c.fin_trait();
        let source = c.relief.h.clone();
        let d = c.derive();
        // La rue verticale x = 0 conserve la pente transversale sculptée.
        let (a, b) = (d.terrain.hauteur([-5.0, 50.0]), d.terrain.hauteur([5.0, 50.0]));
        assert!((a - b).abs() > 0.05);
        assert_eq!(d.terrain.h, source);
    }

    #[test]
    fn niveler_met_les_objets_a_la_meme_altitude_malgre_la_pente() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        c.pinceau(Pinceau::Lever, [0.0, 0.0], 40.0, 6.0, 0.0);
        c.fin_trait();
        let ids: Vec<Id> = [[0.0, 0.0], [25.0, 0.0], [120.0, 0.0]]
            .iter()
            .map(|p| c.poser_objet("floor_4x4", *p, 0.0).expect("poser"))
            .collect();
        let verrouille = c.poser_objet("floor_4x4", [10.0, 10.0], 0.0).expect("poser");
        c.verrouiller_objets(&[verrouille], true).expect("verrou");
        let positions: Vec<P2> = ids.iter().map(|id| c.decor[id].position).collect();
        let sols: Vec<f64> = positions.iter().map(|p| c.derive().terrain.hauteur(*p)).collect();
        assert!(
            sols[0] - sols[2] > 0.5,
            "le pinceau doit créer une pente : {sols:?}"
        );
        let mut tous = ids.clone();
        tous.push(verrouille);
        let (n, bornes) = c.niveler_objets(&tous, sols[0] + 0.3).expect("niveau");
        assert_eq!((n, bornes), (3, 0));
        for id in &ids {
            let (p, dy) = (c.decor[id].position, c.decor[id].decalage_y_m);
            let h = c.derive().terrain.hauteur(p) + dy;
            assert!((h - (sols[0] + 0.3)).abs() < 1e-9, "{h}");
        }
        assert_eq!(
            c.decor[&verrouille].decalage_y_m, 0.0,
            "un objet verrouillé ne bouge pas"
        );
        // Trop haut : borné à 50 m au-dessus du sol, et signalé.
        let (_, bornes) = c.niveler_objets(&ids, sols[0] + 500.0).expect("niveau");
        assert_eq!(bornes, 3);
        assert!(c.niveler_objets(&ids, f64::NAN).is_err());
        // Une seule étape d'historique.
        c.annuler();
        assert!((c.decor[&ids[0]].decalage_y_m - 0.3).abs() < 1e-9);
    }

    /// Onglet Nature : un geste de pinceau = une étape d'historique ; la gomme retire le biome vidé ; un identifiant
    /// ou un rayon piégé est refusé sans rien changer.
    #[test]
    fn peindre_la_nature_d_un_geste() {
        use mcf_vegetation::*;
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 1024.0)).expect("carte");
        let plante = Plante {
            modele: "rtl_chene".into(),
            sorte: Sorte::Arbre,
            poids: 1.0,
            echelle: [0.9, 1.1],
            pente_max: 0.9,
            altitude_m: [-10.0, 900.0],
            espacement_m: 6.0,
            collision: Collision::Tronc { rayon_m: 0.4 },
            distance_m: 1_500.0,
        };
        let biome = Biome {
            nom: "Forêt".into(),
            vignette: "rtl_chene".into(),
            arret_neige: true,
            strates: vec![Strate {
                couche: Couche::Foret,
                densite_ha: 150.0,
                bosquets: Bosquets {
                    echelle_m: 80.0,
                    clairieres: 0.2,
                    densite_clairiere: 0.2,
                },
                plantes: vec![plante],
            }],
        };
        // Trois coups du même geste.
        for x in [0.0, 20.0, 40.0] {
            c.peindre_nature(Some(("foret", &biome)), [x, 0.0], 30.0, 1.0)
                .expect("peindre");
        }
        c.fin_trait();
        let peinte = c.vegetation.biomes["foret"].densite.surface_ha();
        assert!(peinte > 0.2, "{peinte} ha");
        assert_eq!(c.vegetation.biomes["foret"].biome, biome);
        assert!(c.sale.vegetation);
        // Une seule étape : tout part d'un coup.
        c.annuler();
        assert!(c.vegetation.biomes.is_empty());
        c.refaire();
        assert!((c.vegetation.biomes["foret"].densite.surface_ha() - peinte).abs() < 1e-6);

        // Gomme (tous les biomes) : le biome vidé quitte la carte.
        for _ in 0..8 {
            c.peindre_nature(None, [20.0, 0.0], 200.0, 1.0).expect("gommer");
        }
        c.fin_trait();
        assert!(c.vegetation.biomes.is_empty());
        c.annuler();
        assert!(c.vegetation.biomes.contains_key("foret"));

        // Données piégées : refusées, rien ne change.
        let avant = c.vegetation.clone();
        assert!(
            c.peindre_nature(Some(("Forêt!", &biome)), [0.0, 0.0], 30.0, 1.0)
                .is_err()
        );
        assert!(
            c.peindre_nature(Some(("foret", &biome)), [0.0, 0.0], f64::NAN, 1.0)
                .is_err()
        );
        assert!(
            c.peindre_nature(Some(("pins", &biome)), [0.0, 0.0], 30.0, 2.0)
                .is_err()
        );
        c.fin_trait();
        assert_eq!(c.vegetation, avant);
    }
}

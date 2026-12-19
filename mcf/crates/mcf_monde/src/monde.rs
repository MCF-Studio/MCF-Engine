//! [`Monde`] : construction depuis une carte et requêtes sans rendu.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use mcf_carte::fondations::{Assise, CouloirRampe};
use mcf_carte::peinture::{Peinture, Surface};
use mcf_carte::relief::{BLOC_TERRAIN, Relief};
use mcf_carte::routes_peintes::DessinRoutes;
use mcf_carte::{Batiment, Carte, EmpreinteContenu, Fiche, Id, Manifeste, ObjetDecor};
use mcf_geo::P2;

use crate::circulation::{Entrees as EntreesCirculation, GrapheCirculation, OptionsCirculation};
use crate::collisions::{
    Collisions, CollisionsBloc, ContactSol, Impact, Limites, Roles, SourceSol, TriangleCollision,
};
use crate::eau::{Eau, GenreEau, RiviereMonde};
use crate::marqueurs::MarqueurMonde;
use crate::nature::NatureSol;
use crate::panneaux::{AVIS_PANNEAUX_MONDE_MAX, PanneauCollision};
use crate::pietons::{Entrees as EntreesPietons, GraphePietons, LimitesPietons};
use crate::portes::PorteCollision;
use crate::quartiers::{IndexQuartiers, QuartierMonde};
use crate::routes::IndexRoutes;

/// Au-delà de cette hauteur d'eau, la nature du sol est celle du fond (m).
pub const PROFONDEUR_PEU_PROFONDE_M: f64 = 0.5;
/// Couverture de peinture à partir de laquelle le revêtement peint donne la nature du sol.
pub const COUVERTURE_DOMINANTE: f32 = 0.5;

/// Réglages de construction.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Options {
    /// Plafonds de l'index des collisions (refus explicite au-delà).
    pub limites: Limites,
    /// Racine de la bibliothèque des modèles de bâtiments (`catalogue.json` et `.glb`, lecture seule) : les
    /// maillages `-col` des bâtiments modélisés entrent dans l'index des collisions (B-03 étape b). `None` (outil
    /// 2D) : un bâtiment modélisé n'a aucune collision.
    pub racine_modeles: Option<PathBuf>,
    /// Plafonds du graphe des piétons (B-07, refus explicite au-delà).
    pub pietons: LimitesPietons,
    /// Graphe de circulation (B-06) : plafonds (refus explicite au-delà) et règles par classe.
    pub circulation: OptionsCirculation,
    /// Racine de la bibliothèque du décor ([`crate::FICHIER_BIBLIOTHEQUE`] et dossier
    /// [`crate::DOSSIER_BIBLIOTHEQUE`], lecture seule) : chemin du modèle de chaque objet de décor, pour le rendu
    /// (B-05). `None` : aucun modèle de décor connu ([`Monde::fichier_decor`] rend `None`).
    pub racine_decor: Option<PathBuf>,
    /// Panneaux cassables des bâtiments modélisés (vitrines, extra glTF `mcf_cassable` ; `mcf/docs/destruction.md`
    /// § 4.4). Faux (défaut) : l'extra n'est pas lu, les vitrines sont des murs fixes, le monde est celui d'avant
    /// au bit près. Vrai : les maillages des panneaux valides sortent de l'index des collisions et
    /// [`Monde::panneaux`] les liste. L'appelant doit alors tenir leur état et ajouter leurs boîtes à ses
    /// collisions (`mcf_destruction::vitrine`) : sans cela, une vitrine intacte se traverse. Le serveur et ses
    /// clients prennent la même valeur.
    pub panneaux_cassables: bool,
}

/// Refus de construire un monde.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ErreurMonde {
    /// La carte est refusée par `mcf_carte` (lecture, validation).
    #[error("carte refusée : {0}")]
    Carte(String),
    /// Deux éléments portent le même identifiant.
    #[error("identifiant {id} en double ({premier} et {second})")]
    IdEnDouble {
        /// Identifiant.
        id: Id,
        /// Collection du premier élément.
        premier: GenreId,
        /// Collection du second.
        second: GenreId,
    },
    /// Identifiant nul (réservé).
    #[error("identifiant nul dans {0}")]
    IdNul(GenreId),
    /// Table des correspondances refusée.
    #[error("correspondances refusées : {0}")]
    Correspondances(String),
    /// Terrain vide (aucun échantillon).
    #[error("terrain vide")]
    TerrainVide,
    /// Dérivés de la carte non calculés (ne doit pas arriver : `depuis_carte` les calcule).
    #[error("dérivés de la carte absents")]
    DerivesAbsents,
    /// Empreinte du dossier impossible à calculer (lien, nom non portable, plafond, lecture).
    #[error("{0}")]
    Empreinte(String),
    /// Le dossier a changé pendant l'ouverture (éditeur qui enregistre en même temps) : le monde chargé ne
    /// correspondrait pas à son empreinte.
    #[error("carte modifiée pendant l'ouverture : recommencer quand l'enregistrement est fini")]
    CarteModifiee,
    /// Index des quartiers refusé (carte piégée : trop de zones géantes).
    #[error("quartiers refusés : {0}")]
    Quartiers(String),
    /// Index des collisions refusé (plafond de [`Limites`] dépassé).
    #[error("collisions refusées : {0}")]
    Collisions(String),
    /// Bibliothèque des modèles refusée (catalogue, fiche inconnue, `.glb` illisible ou piégé).
    #[error("modèles refusés : {0}")]
    Modeles(String),
    /// Graphe des piétons refusé (plafond de [`LimitesPietons`] dépassé, carte piégée).
    #[error("graphe des piétons refusé : {0}")]
    Pietons(String),
    /// Graphe de circulation refusé (règle invalide, plafond de [`crate::LimitesCirculation`] dépassé).
    #[error("graphe de circulation refusé : {0}")]
    Circulation(String),
    /// Bibliothèque du décor refusée (catalogue absent, illisible ou piégé). Un modèle absent ne refuse rien.
    #[error("bibliothèque du décor refusée : {0}")]
    Decor(String),
}

/// Collection d'un élément identifié de la carte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GenreId {
    /// Nœud du réseau routier.
    Noeud,
    /// Tronçon du réseau routier.
    Troncon,
    /// Ligne électrique.
    LigneElectrique,
    /// Affectation de quartier.
    Quartier,
    /// Zone libre de quartier.
    ZoneQuartier,
    /// Contour nommé.
    Contour,
    /// Calque de référence.
    Reference,
    /// Marqueur.
    Marqueur,
    /// Rivière.
    Riviere,
    /// Grotte ou souterrain.
    Grotte,
    /// Bâtiment.
    Batiment,
    /// Objet de décor.
    Decor,
}

impl std::fmt::Display for GenreId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Noeud => "nœud",
            Self::Troncon => "tronçon",
            Self::LigneElectrique => "ligne électrique",
            Self::Quartier => "quartier",
            Self::ZoneQuartier => "zone de quartier",
            Self::Contour => "contour",
            Self::Reference => "calque de référence",
            Self::Marqueur => "marqueur",
            Self::Riviere => "rivière",
            Self::Grotte => "grotte",
            Self::Batiment => "bâtiment",
            Self::Decor => "décor",
        })
    }
}

/// Sort d'un identifiant connu du serveur de jeu, dans ce monde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Correspondance {
    /// L'élément existe (un élément présent l'emporte sur une ancienne correspondance : annulation dans l'éditeur).
    Present(GenreId),
    /// Remplacé (chaîne suivie jusqu'au bout) par cet élément présent.
    Remplace {
        /// Remplaçant final.
        par: Id,
        /// Sa collection.
        genre: GenreId,
    },
    /// Supprimé : correspondance vers « supprimé », ou remplaçant final absent de la carte.
    Supprime,
    /// Jamais vu : ni présent ni dans la table.
    Inconnu,
}

/// Bloc de la grille fixe du monde (côté : [`BLOC_TERRAIN`] échantillons de relief). Base du streaming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlocId {
    /// Colonne (X croissant).
    pub x: u32,
    /// Ligne (Z croissant, vers le sud).
    pub z: u32,
}

/// Monde chargé depuis un projet de carte. Immuable une fois construit, partageable entre threads (`Arc<Monde>`).
/// Lecture seule de bout en bout : il n'écrit rien et n'ouvre aucune connexion.
#[derive(Debug)]
pub struct Monde {
    manifeste: Manifeste,
    terrain: Arc<Relief>,
    peinture: Peinture,
    routes: IndexRoutes,
    rivieres: Vec<RiviereMonde>,
    ids: BTreeMap<Id, GenreId>,
    correspondances: BTreeMap<Id, Option<Id>>,
    empreinte: Option<EmpreinteContenu>,
    marqueurs: Vec<MarqueurMonde>,
    quartiers: IndexQuartiers,
    collisions: Collisions,
    pietons: GraphePietons,
    circulation: GrapheCirculation,
    batiments: BTreeMap<Id, Batiment>,
    /// Assises des bâtiments avec fondation (`Derive::assises`) : sol (`y0`) lu par le rendu et les collisions.
    assises: BTreeMap<Id, Assise>,
    /// Couloirs creusés des rampes côté amont (`Derive::couloirs`, F4 b) : rampes amont du rendu et des collisions.
    couloirs: BTreeMap<Id, Vec<CouloirRampe>>,
    decor: BTreeMap<Id, ObjetDecor>,
    fiches: BTreeMap<String, Fiche>,
    /// Construit avec [`Options::racine_modeles`] (bibliothèque de modèles de bâtiments).
    avec_modeles: bool,
    /// Fiches dont le modèle n'a aucun `-col` fixe : bâtiments en bloc plein (E-42).
    fiches_en_bloc: BTreeSet<String>,
    /// Panneaux cassables refusés (diagnostic) : ils restent des murs.
    avis_panneaux: Vec<String>,
    modeles_decor: crate::decor::ModelesDecor,
    revision: u64,
}

/// Révisions des mondes construits par ce processus.
static REVISION: AtomicU64 = AtomicU64::new(0);

fn recenser_ids(carte: &Carte) -> Result<BTreeMap<Id, GenreId>, ErreurMonde> {
    let mut ids = BTreeMap::new();
    let mut ajouter = |genre: GenreId, it: &mut dyn Iterator<Item = Id>| -> Result<(), ErreurMonde> {
        for id in it {
            if id.0 == 0 {
                return Err(ErreurMonde::IdNul(genre));
            }
            if let Some(premier) = ids.insert(id, genre) {
                return Err(ErreurMonde::IdEnDouble {
                    id,
                    premier,
                    second: genre,
                });
            }
        }
        Ok(())
    };
    ajouter(GenreId::Noeud, &mut carte.reseau.noeuds.keys().copied())?;
    ajouter(GenreId::Troncon, &mut carte.reseau.troncons.keys().copied())?;
    ajouter(
        GenreId::LigneElectrique,
        &mut carte.reseau.lignes_electriques.keys().copied(),
    )?;
    ajouter(
        GenreId::Quartier,
        &mut carte.quartiers.affectations.keys().copied(),
    )?;
    ajouter(GenreId::ZoneQuartier, &mut carte.quartiers.zones.keys().copied())?;
    ajouter(GenreId::Contour, &mut carte.contours.contours.keys().copied())?;
    ajouter(
        GenreId::Reference,
        &mut carte.references.references.keys().copied(),
    )?;
    ajouter(GenreId::Marqueur, &mut carte.paysage.marqueurs.keys().copied())?;
    ajouter(GenreId::Riviere, &mut carte.paysage.rivieres.keys().copied())?;
    ajouter(GenreId::Grotte, &mut carte.paysage.grottes.keys().copied())?;
    ajouter(GenreId::Batiment, &mut carte.batiments.keys().copied())?;
    ajouter(GenreId::Decor, &mut carte.decor.keys().copied())?;
    Ok(ids)
}

impl Monde {
    /// Ouvre un dossier de projet pour le jeu (validation stricte de `mcf_carte`, table des correspondances
    /// comprise), construit le monde et calcule son empreinte ([`Monde::empreinte_contenu`]). Rien n'est lu dans
    /// `exports/` ni `references/` (`Carte::ouvrir_pour_jeu`). L'empreinte est calculée avant et après la lecture :
    /// si le dossier a changé entre les deux, refus ([`ErreurMonde::CarteModifiee`]).
    pub fn ouvrir(dossier: &Path, options: &Options) -> Result<Monde, ErreurMonde> {
        let avant = mcf_carte::empreinte_dossier(dossier).map_err(ErreurMonde::Empreinte)?;
        let mut carte = Carte::ouvrir_pour_jeu(dossier).map_err(ErreurMonde::Carte)?;
        let mut monde = Self::depuis_carte(&mut carte, options)?;
        let apres = mcf_carte::empreinte_dossier(dossier).map_err(ErreurMonde::Empreinte)?;
        if apres != avant {
            return Err(ErreurMonde::CarteModifiee);
        }
        monde.empreinte = Some(avant);
        Ok(monde)
    }

    /// Construit depuis une carte déjà ouverte (l'éditeur : pas de relecture du disque, sauf la table des
    /// correspondances du dossier de la carte s'il existe). Le terrain final est partagé avec la carte, sans copie.
    pub fn depuis_carte(carte: &mut Carte, options: &Options) -> Result<Monde, ErreurMonde> {
        let ids = recenser_ids(carte)?;
        let table = match &carte.dossier {
            Some(d) => mcf_carte::io::lire_correspondances(d)
                .map_err(ErreurMonde::Correspondances)?
                .table(),
            None => BTreeMap::new(),
        };
        let correspondances = resoudre(&table, &ids);
        // Modèles lus avant le terrain final : les portes de garage donnent les couloirs des rampes amont (F4 b).
        let modeles = match &options.racine_modeles {
            Some(racine) => Some(
                crate::modeles::Modeles::charger(
                    racine,
                    carte
                        .batiments
                        .values()
                        .filter_map(|b| b.modele.as_ref().map(|m| m.fiche.as_str())),
                    &options.limites.glb,
                    options.panneaux_cassables,
                )
                .map_err(ErreurMonde::Modeles)?,
            ),
            None => None,
        };
        // Couloirs sur le relief source et les assises (qui ne dépendent pas du terrain final : pas de boucle), puis
        // terrain final creusé. Même calcul que l'éditeur : même terrain, au bit près. Sans bibliothèque de modèles,
        // aucune porte : les couloirs déjà donnés à la carte (éditeur) restent.
        carte.derive();
        if let Some(m) = &modeles
            && let Some(d) = carte.derive_a_jour()
        {
            let couloirs =
                crate::collisions::couloirs_batiments(&carte.batiments, &d.assises, m, &carte.relief);
            carte.fixer_couloirs(couloirs);
        }
        carte.derive();
        let derive = carte.derive_a_jour().ok_or(ErreurMonde::DerivesAbsents)?;
        if derive.terrain.nx < 2 || derive.terrain.nz < 2 {
            return Err(ErreurMonde::TerrainVide);
        }
        let terrain = Arc::clone(&derive.terrain);
        let rivieres = derive
            .rivieres
            .iter()
            .filter_map(|(id, (_, p))| RiviereMonde::depuis_profil(*id, p))
            .collect();
        let dessin = DessinRoutes::construire(&carte.reseau, &derive.geo, &carte.manifeste.profils);
        let (origine, _) = carte.manifeste.bornes();
        let routes = IndexRoutes::construire(dessin, origine, carte.manifeste.taille_m);
        let marqueurs = carte
            .paysage
            .marqueurs
            .iter()
            .map(|(id, m)| MarqueurMonde::depuis(*id, m, &terrain))
            .collect();
        let (bas, haut) = carte.manifeste.bornes();
        let quartiers = IndexQuartiers::construire(&carte.quartiers, &derive.ilots, [bas, haut])
            .map_err(ErreurMonde::Quartiers)?;
        let cote_bloc = BLOC_TERRAIN as f64 * terrain.resolution;
        let nb_blocs = (
            terrain.nx.div_ceil(BLOC_TERRAIN) as u32,
            terrain.nz.div_ceil(BLOC_TERRAIN) as u32,
        );
        let collisions = Collisions::construire_avec_couloirs(
            &terrain,
            cote_bloc,
            nb_blocs,
            &derive.grottes,
            &carte.batiments,
            &derive.assises,
            &derive.couloirs,
            modeles.as_ref(),
            &options.limites,
        )
        .map_err(ErreurMonde::Collisions)?;
        let pietons = GraphePietons::construire(
            &EntreesPietons {
                reseau: &carte.reseau,
                geo: &derive.geo,
                altitudes: &derive.altitudes,
                profils: &carte.manifeste.profils,
                batiments: &carte.batiments,
                terrain: &terrain,
            },
            &options.pietons,
        )
        .map_err(ErreurMonde::Pietons)?;
        let circulation = GrapheCirculation::construire(
            &EntreesCirculation {
                reseau: &carte.reseau,
                geo: &derive.geo,
                altitudes: &derive.altitudes,
                profils: &carte.manifeste.profils,
                decor: &carte.decor,
                terrain: &terrain,
                origine: terrain.origine,
                cote_bloc_m: cote_bloc,
                nb_blocs,
            },
            &options.circulation,
        )
        .map_err(ErreurMonde::Circulation)?;
        let avec_modeles = modeles.is_some();
        let avis_panneaux: Vec<String> = modeles
            .iter()
            .flat_map(|m| m.avis_panneaux())
            .chain(collisions.avis_panneaux())
            .take(AVIS_PANNEAUX_MONDE_MAX)
            .cloned()
            .collect();
        let fiches = modeles.as_ref().map(|m| m.fiches()).unwrap_or_default();
        let fiches_en_bloc = modeles.as_ref().map(|m| m.fiches_en_bloc()).unwrap_or_default();
        let modeles_decor = match &options.racine_decor {
            Some(racine) => crate::decor::charger(racine, carte.decor.values().map(|o| o.modele.as_str()))
                .map_err(ErreurMonde::Decor)?,
            None => crate::decor::ModelesDecor::default(),
        };
        Ok(Monde {
            manifeste: carte.manifeste.clone(),
            terrain,
            peinture: carte.peinture.clone(),
            routes,
            rivieres,
            ids,
            correspondances,
            empreinte: None,
            marqueurs,
            quartiers,
            collisions,
            pietons,
            circulation,
            batiments: carte.batiments.clone(),
            assises: derive.assises.clone(),
            couloirs: derive.couloirs.clone(),
            decor: carte.decor.clone(),
            fiches,
            avec_modeles,
            fiches_en_bloc,
            avis_panneaux,
            modeles_decor,
            revision: REVISION.fetch_add(1, Ordering::Relaxed) + 1,
        })
    }

    // --- Informations

    /// Graphe de circulation (B-06) : voies, mouvements aux carrefours, priorités, feux ; voie la plus proche et
    /// voies d'un bloc.
    pub fn circulation(&self) -> &GrapheCirculation {
        &self.circulation
    }

    /// Graphe des piétons (B-07) : trottoirs, coins, passages ; plus court chemin et destination tirée d'une graine.
    pub fn pietons(&self) -> &GraphePietons {
        &self.pietons
    }

    /// Coins `(x, z)` minimal et maximal de la carte (m).
    pub fn bornes(&self) -> [P2; 2] {
        let (a, b) = self.manifeste.bornes();
        [a, b]
    }

    /// Le point est-il dans la carte ?
    pub fn contient(&self, p: P2) -> bool {
        self.manifeste.contient(p)
    }

    /// Niveau de la mer (m), s'il y en a une.
    pub fn niveau_eau(&self) -> Option<f64> {
        self.manifeste.niveau_eau_m
    }

    /// Empreinte du contenu de la carte (SHA-256, format v1 de `mcf_carte::empreinte`), comparée par le client et
    /// le serveur à la connexion. `Some` pour un monde ouvert depuis le disque ([`Monde::ouvrir`]) ; `None` pour un
    /// monde construit depuis une carte en mémoire ([`Monde::depuis_carte`], l'éditeur), dont le contenu peut
    /// différer du disque.
    pub fn empreinte_contenu(&self) -> Option<&EmpreinteContenu> {
        self.empreinte.as_ref()
    }

    /// Marqueurs de la carte, dans l'ordre croissant des identifiants (ordre stable).
    pub fn marqueurs(&self) -> &[MarqueurMonde] {
        &self.marqueurs
    }

    /// Marqueurs d'un type de jeu (`apparition_joueur`, `comptoir`…), dans l'ordre des identifiants.
    pub fn marqueurs_de_type<'a>(&'a self, genre: &'a str) -> impl Iterator<Item = &'a MarqueurMonde> + 'a {
        self.marqueurs.iter().filter(move |m| m.genre == genre)
    }

    /// Quartier en `p` (famille, densité, nom) : le plus petit contour qui le contient (zone libre dans un îlot :
    /// la zone). `None` hors de tout quartier. Une affectation dont l'îlot n'existe plus est ignorée.
    pub fn quartier_en(&self, p: P2) -> Option<&QuartierMonde> {
        self.quartiers.quartier_en(p)
    }

    /// Zones typées (zones libres avec un type de jeu) qui contiennent `p`, par identifiant croissant.
    pub fn zones_en(&self, p: P2) -> Vec<&QuartierMonde> {
        self.quartiers.zones_en(p)
    }

    /// Zones typées dont le rectangle englobant touche le rectangle de coins `a` et `b`, par identifiant croissant.
    pub fn zones_dans(&self, a: P2, b: P2) -> impl Iterator<Item = &QuartierMonde> {
        self.quartiers.zones_dans(a, b)
    }

    /// Tous les quartiers (îlots affectés et zones libres), par identifiant croissant.
    pub fn quartiers(&self) -> &[QuartierMonde] {
        self.quartiers.tous()
    }

    /// Révision : différente pour chaque monde construit par ce processus.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Terrain final partagé (grille d'altitudes).
    pub fn terrain(&self) -> &Relief {
        &self.terrain
    }

    /// Nombre de triangles de chaussée indexés (diagnostic).
    pub fn nb_triangles_routes(&self) -> usize {
        self.routes.nb_triangles()
    }

    /// Dessin routier complet (chaussées, carrefours, îlots et marquages), lu par le rendu (B-04).
    pub fn dessin_routes(&self) -> &DessinRoutes {
        self.routes.dessin()
    }

    /// Peinture du sol (revêtements peints à la main), lue par le rendu (B-04).
    pub fn peinture(&self) -> &Peinture {
        &self.peinture
    }

    /// Manifeste de la carte (bornes, résolutions, niveau de la mer, profils).
    pub fn manifeste(&self) -> &Manifeste {
        &self.manifeste
    }

    // --- Bâti et décor (B-05)

    /// Bâtiments de la carte, par identifiant croissant (lus par le rendu).
    pub fn batiments(&self) -> &BTreeMap<Id, Batiment> {
        &self.batiments
    }

    /// Assise du bâtiment `id` s'il a une fondation (F2 c) : il est posé à son `y0`, pas sur le terrain final.
    pub fn assise(&self, id: Id) -> Option<&Assise> {
        self.assises.get(&id)
    }

    /// Couloirs creusés des rampes côté amont du bâtiment `id` (F4 b) ; vide s'il n'en a pas.
    pub fn couloirs(&self, id: Id) -> &[CouloirRampe] {
        self.couloirs.get(&id).map_or(&[][..], Vec::as_slice)
    }

    /// Objets du décor, par identifiant croissant (lus par le rendu).
    pub fn decor(&self) -> &BTreeMap<Id, ObjetDecor> {
        &self.decor
    }

    /// Fiche du catalogue des modèles de bâtiments : seulement celles que la carte utilise, et seulement si le monde
    /// est construit avec [`Options::racine_modeles`]. Chemin du modèle : `fiche.fichier`, relatif à cette racine.
    pub fn fiche(&self, id: &str) -> Option<&Fiche> {
        self.fiches.get(id)
    }

    /// Le bâtiment prend-il la forme de son modèle (sinon : son bloc) ? Vrai seulement pour un bâtiment modélisé
    /// dans un monde construit avec [`Options::racine_modeles`], dont la fiche a au moins un `-col` fixe (E-42 :
    /// sinon, bloc plein). Le rendu et l'index des collisions suivent la même règle : un bloc dessiné est aussi un
    /// bloc plein dans l'index, un modèle dessiné a les collisions de ses `-col`.
    pub fn en_modele(&self, b: &Batiment) -> bool {
        crate::collisions::en_modele(b, self.avec_modeles, &self.fiches_en_bloc)
    }

    /// Fiches de la carte dont le modèle n'a aucun `-col` fixe (E-42) : leurs bâtiments sont dessinés et rangés en
    /// bloc plein. L'hôte (client, serveur) en fait un avertissement au chargement, une fois par fiche.
    pub fn fiches_en_bloc(&self) -> &BTreeSet<String> {
        &self.fiches_en_bloc
    }

    /// Chemin du modèle de décor `modele` (identifiant de la bibliothèque), relatif au dossier
    /// [`crate::DOSSIER_BIBLIOTHEQUE`] (séparateur `/`). `None` : modèle inconnu, fichier absent ou refusé, ou monde
    /// construit sans [`Options::racine_decor`].
    pub fn fichier_decor(&self, modele: &str) -> Option<&str> {
        self.modeles_decor.chemins.get(modele).map(String::as_str)
    }

    /// Modèles de décor demandés par la carte et introuvables (diagnostic ; vide sans [`Options::racine_decor`]).
    pub fn modeles_decor_absents(&self) -> &BTreeSet<String> {
        &self.modeles_decor.absents
    }

    // --- Sol

    /// Altitude du sol **affiché** en `p` (mêmes triangles que le maillage du terrain). Hors carte : bord prolongé.
    pub fn hauteur(&self, p: P2) -> f64 {
        self.terrain.hauteur_maillage(p)
    }

    /// Normale (unitaire, Y vers le haut) du triangle de terrain sous `p` : cohérente avec [`Monde::hauteur`].
    pub fn normale(&self, p: P2) -> [f64; 3] {
        let t = &*self.terrain;
        let res = t.resolution;
        let fx = ((p[0] - t.origine[0]) / res).clamp(0.0, (t.nx - 1) as f64);
        let fz = ((p[1] - t.origine[1]) / res).clamp(0.0, (t.nz - 1) as f64);
        let (x0, z0) = (
            (fx.floor() as usize).min(t.nx - 2),
            (fz.floor() as usize).min(t.nz - 2),
        );
        let (x1, z1) = (x0 + 1, z0 + 1);
        let (tx, tz) = (fx - x0 as f64, fz - z0 as f64);
        let g = |x: usize, z: usize| f64::from(t.h[t.index(x, z)]);
        let (dx, dz) = if tx + tz <= 1.0 {
            ((g(x1, z0) - g(x0, z0)) / res, (g(x0, z1) - g(x0, z0)) / res)
        } else {
            ((g(x1, z1) - g(x0, z1)) / res, (g(x1, z1) - g(x1, z0)) / res)
        };
        let l = (dx * dx + 1.0 + dz * dz).sqrt();
        [-dx / l, 1.0 / l, -dz / l]
    }

    /// Mer ou rivière au-dessus du sol en `p` (la plus haute surface si les deux). Hors carte : `None`.
    pub fn eau_en(&self, p: P2) -> Option<Eau> {
        if !self.contient(p) {
            return None;
        }
        let h = self.hauteur(p);
        let mut eau = self.niveau_eau().filter(|n| h < *n).map(|niveau| Eau {
            genre: GenreEau::Mer,
            niveau,
            profondeur: niveau - h,
        });
        for r in &self.rivieres {
            if let Some(niveau) = r.niveau_en(p).filter(|n| h < *n)
                && eau.is_none_or(|e| niveau > e.niveau)
            {
                eau = Some(Eau {
                    genre: GenreEau::Riviere(r.id),
                    niveau,
                    profondeur: niveau - h,
                });
            }
        }
        eau
    }

    /// Nature du sol en `p`, dans l'ordre du rendu : peinture manuelle (couverture d'au moins
    /// [`COUVERTURE_DOMINANTE`]), puis revêtement des routes, puis terrain nu (herbe). Sous une eau d'au plus
    /// [`PROFONDEUR_PEU_PROFONDE_M`] : [`NatureSol::EauPeuProfonde`] ; plus profond : la nature du fond. Hors carte :
    /// [`NatureSol::Inconnu`].
    pub fn nature_sol(&self, p: P2) -> NatureSol {
        if !self.contient(p) {
            return NatureSol::Inconnu;
        }
        if self
            .eau_en(p)
            .is_some_and(|e| e.profondeur <= PROFONDEUR_PEU_PROFONDE_M)
        {
            return NatureSol::EauPeuProfonde;
        }
        if let Some((s, couverture)) = self.peinture.surface(&self.manifeste, p)
            && couverture >= COUVERTURE_DOMINANTE
        {
            return NatureSol::depuis_surface(s);
        }
        self.routes
            .surface(p)
            .and_then(Surface::depuis_code)
            .map_or(NatureSol::Herbe, NatureSol::depuis_surface)
    }

    /// Adhérence relative d'un pneu en `p` (1 = bitume sec) au `mouillage` donné (0 = sec, 1 = détrempé) : route
    /// ou herbe, mêlée à la peinture selon sa couverture (comme le rendu). L'eau n'est pas comptée (le pneu touche
    /// le fond).
    pub fn adherence(&self, p: P2, mouillage: f32) -> f32 {
        let base = self
            .routes
            .surface(p)
            .and_then(Surface::depuis_code)
            .map_or(NatureSol::Herbe.adherence_a(mouillage), |s| {
                s.adherence_a(mouillage)
            });
        self.peinture.adherence(&self.manifeste, p, base, mouillage)
    }

    // --- Sol à plusieurs niveaux et collisions (B-03, étape a)

    /// Premier sol sous `p` (x, y, z), à `descente_max` m au plus sous `p` : toit, sol de grotte, terrain (sauf là où
    /// une grotte le perce). Un sol au-dessus de `p` (étage, tablier, plafond) n'est pas vu. `None` : rien dessous,
    /// hors carte, ou nombres non finis. Égalité de hauteur : le triangle de plus petit numéro, puis le terrain.
    /// Résultat identique au bit près sur Windows et Linux.
    pub fn sol_sous(&self, p: [f64; 3], descente_max: f64) -> Option<ContactSol> {
        if !(p.iter().all(|v| v.is_finite()) && descente_max.is_finite() && descente_max >= 0.0)
            || !self.contient([p[0], p[2]])
        {
            return None;
        }
        let (y, normale, source, nature) = self.collisions.sol_sous(&self.terrain, p, descente_max)?;
        Some(ContactSol {
            y,
            normale,
            nature: nature.unwrap_or_else(|| self.nature_sol([p[0], p[2]])),
            source,
        })
    }

    /// Premier point touché (terrain, sols, parois des rôles de `filtre`) par le rayon `o + t·d`, `t` dans
    /// [0 ; `t_max`] ; `d` unitaire pour que `t` soit une distance. Les roues prennent [`Roles::ROUES`] (sols et
    /// terrain : [`crate::SolMonde`]), la caméra et les balles [`Roles::TOUS`]. Nature d'un point du terrain :
    /// [`Monde::nature_sol`]. `None` : rien touché, ou nombres non finis, `d` nul, `t_max` négatif.
    pub fn rayon(&self, o: [f64; 3], d: [f64; 3], t_max: f64, filtre: Roles) -> Option<Impact> {
        let finis = o.iter().chain(d.iter()).all(|v| v.is_finite()) && t_max.is_finite();
        if !finis || t_max < 0.0 || d == [0.0; 3] {
            return None;
        }
        let mut i = self.collisions.rayon(&self.terrain, o, d, t_max, filtre)?;
        if i.source == SourceSol::Terrain {
            i.nature = self.nature_sol([i.point[0], i.point[2]]);
        }
        Some(i)
    }

    /// Le terrain est-il percé en `p` (entrée d'une grotte, ou au-dessus du sol d'une cavité : un `-col` qui descend
    /// de plus de [`crate::PROFONDEUR_CAVITE_M`] sous le sol de son modèle) ? Le jeu ne pose alors aucun sol de
    /// terrain.
    pub fn terrain_troue(&self, p: P2) -> bool {
        p[0].is_finite() && p[1].is_finite() && self.contient(p) && self.collisions.troue(&self.terrain, p)
    }

    /// Triangles de collision d'un bloc, en coordonnées du monde (`f64`, ordre fixe par numéro), avec leur source
    /// et leur nature : les données du noyau de collision du jeu (même code au serveur et au client). Les
    /// [`Monde::grands_triangles`] s'y ajoutent pour tous les blocs. `None` : bloc sans triangle.
    pub fn collisions_bloc(&self, bloc: BlocId) -> Option<&CollisionsBloc> {
        self.collisions.bloc(bloc)
    }

    /// Triangles qui touchent plus de [`crate::MAX_BLOCS_PAR_TRIANGLE`] blocs : communs à tous les blocs (vide sur
    /// une carte normale).
    pub fn grands_triangles(&self) -> &[TriangleCollision] {
        self.collisions.grands()
    }

    /// Nombre de triangles de collision (diagnostic ; un triangle à cheval sur des blocs compte une fois).
    pub fn nb_triangles_collision(&self) -> usize {
        self.collisions.nb_triangles()
    }

    /// Portes et volets animables des bâtiments modélisés : une boîte orientée par porte (position fermée) et son
    /// mouvement (C-2026-12-10-OUVRANTS). Triés par [`PorteCollision::id`] : même ordre chez le serveur et le client
    /// (le rang peut servir de numéro réseau). Hors de l'index : le jeu tient leur état et les ajoute à ses
    /// collisions avec [`PorteCollision::boite_a`].
    pub fn portes(&self) -> &[PorteCollision] {
        self.collisions.portes()
    }

    /// Panneaux cassables des bâtiments modélisés (vitrines) : une boîte orientée par panneau intact et son seuil
    /// de rupture (`mcf/docs/destruction.md` § 4.4). Triés par (bâtiment, indice du nœud) : même ordre chez le
    /// serveur et le client. Hors de l'index : l'appelant tient leur état et ajoute leurs boîtes à ses collisions
    /// tant qu'ils sont intacts. Vide sans [`Options::panneaux_cassables`] : les vitrines sont alors des murs de
    /// l'index.
    pub fn panneaux(&self) -> &[PanneauCollision] {
        self.collisions.panneaux()
    }

    /// Panneaux cassables refusés (fiche ou bâtiment, nœud, raison), en nombre borné (diagnostic). Un panneau
    /// refusé reste un mur de l'index. Vide sans [`Options::panneaux_cassables`].
    pub fn panneaux_refuses(&self) -> &[String] {
        &self.avis_panneaux
    }

    /// Bâtiments modélisés sans `-col` fixe : rangés en bloc (empreinte × hauteur) dans l'index (diagnostic).
    pub fn modeles_en_bloc(&self) -> &[Id] {
        self.collisions.modeles_en_bloc()
    }

    /// Mémoire estimée de l'index des collisions (octets, diagnostic).
    pub fn octets_collisions(&self) -> usize {
        self.collisions.octets()
    }

    // --- Blocs

    fn cote_bloc_m(&self) -> f64 {
        BLOC_TERRAIN as f64 * self.terrain.resolution
    }

    fn nb_blocs(&self) -> (u32, u32) {
        (
            self.terrain.nx.div_ceil(BLOC_TERRAIN) as u32,
            self.terrain.nz.div_ceil(BLOC_TERRAIN) as u32,
        )
    }

    /// Bloc qui contient `p` (`None` hors carte).
    pub fn bloc_de(&self, p: P2) -> Option<BlocId> {
        if !self.contient(p) {
            return None;
        }
        let (nx, nz) = self.nb_blocs();
        let o = self.terrain.origine;
        let c = self.cote_bloc_m();
        let i = |v: f64, o: f64, n: u32| (((v - o) / c).floor().max(0.0) as u32).min(n - 1);
        Some(BlocId {
            x: i(p[0], o[0], nx),
            z: i(p[1], o[1], nz),
        })
    }

    /// Blocs qui touchent le rectangle `[a, b]` (coins quelconques), bornés à la carte.
    pub fn blocs_dans(&self, a: P2, b: P2) -> impl Iterator<Item = BlocId> + use<> {
        let [ca, cb] = self.bornes();
        let lo = [a[0].min(b[0]).max(ca[0]), a[1].min(b[1]).max(ca[1])];
        let hi = [a[0].max(b[0]).min(cb[0]), a[1].max(b[1]).min(cb[1])];
        let coins = (lo[0] <= hi[0] && lo[1] <= hi[1])
            .then(|| self.bloc_de(lo).zip(self.bloc_de(hi)))
            .flatten();
        let (x0, z0, x1, z1) = coins.map_or((1, 1, 0, 0), |(p, q)| (p.x, p.z, q.x, q.z));
        (z0..=z1).flat_map(move |z| (x0..=x1).map(move |x| BlocId { x, z }))
    }

    /// Rectangle `[min, max]` couvert par un bloc (m).
    pub fn rectangle_bloc(&self, b: BlocId) -> [P2; 2] {
        let o = self.terrain.origine;
        let c = self.cote_bloc_m();
        let a = [o[0] + f64::from(b.x) * c, o[1] + f64::from(b.z) * c];
        [a, [a[0] + c, a[1] + c]]
    }

    // --- Identifiants stables

    /// Collection d'un élément présent.
    pub fn genre_id(&self, id: Id) -> Option<GenreId> {
        self.ids.get(&id).copied()
    }

    /// Nombre d'éléments identifiés.
    pub fn nb_ids(&self) -> usize {
        self.ids.len()
    }

    /// Sort d'un identifiant (données persistantes du serveur de jeu) dans ce monde.
    pub fn correspondance(&self, id: Id) -> Correspondance {
        if let Some(g) = self.genre_id(id) {
            return Correspondance::Present(g);
        }
        // Chaînes déjà résolues à la construction ([`resoudre`]) : temps logarithmique.
        match self.correspondances.get(&id) {
            None => Correspondance::Inconnu,
            Some(Some(par)) => match self.genre_id(*par) {
                Some(genre) => Correspondance::Remplace { par: *par, genre },
                None => Correspondance::Supprime,
            },
            Some(None) => Correspondance::Supprime,
        }
    }
}

/// Résout chaque ancien identifiant absent de la carte vers son remplaçant final présent (`None` : supprimé). La
/// chaîne s'arrête au premier élément présent (il l'emporte). Temps linéaire : chaque identifiant n'est résolu
/// qu'une fois ; une chaîne qui en rejoint une autre déjà résolue reprend son résultat.
fn resoudre(table: &BTreeMap<Id, Option<Id>>, ids: &BTreeMap<Id, GenreId>) -> BTreeMap<Id, Option<Id>> {
    let mut resolu: BTreeMap<Id, Option<Id>> = BTreeMap::new();
    for &depart in table.keys() {
        if ids.contains_key(&depart) || resolu.contains_key(&depart) {
            continue;
        }
        let mut chemin = Vec::new();
        let mut id = depart;
        let fin = loop {
            if ids.contains_key(&id) {
                break Some(id);
            }
            if let Some(r) = resolu.get(&id) {
                break *r;
            }
            // Seuls les anciens identifiants de la table sont résolus ; un remplaçant absent et jamais remplacé
            // finit la chaîne (supprimé) sans entrer dans la table.
            let Some(suivant) = table.get(&id) else {
                break None;
            };
            chemin.push(id);
            // Table validée sans boucle par `mcf_carte` ; la borne garde la boucle finie quoi qu'il arrive.
            if chemin.len() > table.len() {
                break None;
            }
            match suivant {
                Some(n) => id = *n,
                None => break None,
            }
        };
        for c in chemin {
            resolu.insert(c, fin);
        }
    }
    resolu
}

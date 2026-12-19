//! Définition d'un objet du décor : sa fiche ([`crate::fiche`]) et les pièces de son modèle `.glb`, vérifiées
//! ensemble (`destruction.md` § 4.1, menace M2).
//!
//! Le modèle est un fichier **non fiable**, comme la fiche. Il est lu par `mcf_monde::glb` (lecture bornée, rien
//! n'est exécuté). Ce module applique ensuite le contrat des objets dynamiques (`objets-dynamiques.md` § 2) :
//!
//! | Nœud du modèle | Sens |
//! |---|---|
//! | `<nom>-col` hors de toute pièce | collision de l'objet entier : obstacle au repos |
//! | `MORCEAU_<n>` | pièce qui se détache à la rupture ; `n` de 1 à 32 |
//! | `MORCEAU_<n>-col`, ou un `-col` sous `MORCEAU_<n>` | collision de cette pièce |
//! | `SOCLE` | pièce qui reste au sol |
//! | `SOCLE-col`, ou un `-col` sous `SOCLE` | collision du socle (facultative) |
//! | `SOCK_LUMIERE`, `SOCK_LUMIERE_<suffixe>` | place d'une lampe ; le faisceau part vers −Z du nœud |
//!
//! Règles :
//! - **La pièce d'un nœud** est donnée par son nom, sinon par son ancêtre le plus proche qui est une pièce. Une pièce
//!   n'est jamais sous une autre pièce.
//! - **Les pièces ne comptent que pour la classe `cassable`.** Pour `mobile`, l'objet bouge en entier. Pour `fixe`,
//!   les `-col` ne sont pas lus : la collision fixe est celle du monde (`mcf_monde`).
//! - **Fiche et modèle disent la même chose** : les `MORCEAU_<n>` du modèle sont ceux de la fiche, ni plus ni moins.
//! - **Un `-col` est une boîte** au lot 1 : enveloppe convexe de 64 sommets au plus, mesurée sur les axes de son nœud.
//! - **Masse d'une pièce** : la masse de la fiche, partagée selon le volume des boîtes (morceaux et socle).
//! - Un modèle incohérent est refusé **en entier**, avec le nom du modèle et de la pièce dans le message. Rien n'est
//!   corrigé en silence. L'appelant décide alors que l'objet est `fixe`, avec un avertissement (Q-E1).
//!
//! Limite connue : un LOD fait main d'une pièce (`MORCEAU_1_LOD1`) est refusé. Le contrat ne le décrit pas encore.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::File,
    io::{BufReader, Cursor, Read, Seek},
    path::Path,
};

use mcf_monde::{
    LimitesGlb, Obb,
    glb::{NoeudGlb, lire_noeuds},
};
use thiserror::Error;

use crate::fiche::{
    Classe, Comportement, ErreurFiche, Fiche, MORCEAUX_MAX, PREFIXE_MORCEAU, lire_voisine, nom_morceau,
    numero_morceau, texte_court,
};

/// Nombre maximal de sommets différents d'un maillage `-col` (`objets-dynamiques.md` § 2).
pub const SOMMETS_COL_MAX: usize = 64;
/// Nombre maximal de sockets de lampe d'un modèle.
pub const LUMIERES_MAX: usize = 8;
/// Bornes de la demi-longueur d'une boîte de collision, sur chaque axe (m) : de 1 cm à 50 m de côté.
pub const BORNES_DEMI_COL_M: (f64, f64) = (0.005, 25.0);
/// Masse minimale d'un morceau (kg). Le partage par volume peut donner presque zéro à une petite pièce.
pub const MASSE_MIN_MORCEAU_KG: f32 = 0.1;
/// Nombre maximal de nœuds du modèle d'un objet `cassable` ou `mobile`.
pub const NOEUDS_MAX: usize = 2_000;

/// Écart toléré d'un sommet devant le plan d'une face, pour dire qu'un `-col` est convexe (m).
const TOLERANCE_CONVEXE_M: f64 = 1e-3;
/// Nom du nœud qui reste au sol.
const NOM_SOCLE: &str = "SOCLE";
/// Nom, ou préfixe du nom, d'un socket de lampe.
const NOM_SOCKET_LUMIERE: &str = "SOCK_LUMIERE";
/// Nombre de `-col` lus au plus : objet entier, socle, morceaux.
const COLS_MAX: usize = MORCEAUX_MAX + 2;
/// Triangles d'une enveloppe convexe de [`SOMMETS_COL_MAX`] sommets : 2 × 64 − 4.
const TRIANGLES_COL_MAX: usize = 2 * SOMMETS_COL_MAX - 4;

/// Pièce d'un objet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Piece {
    /// L'objet entier : tout ce qui n'est ni le socle ni un morceau.
    Objet,
    /// Le socle (`SOCLE`) : il reste au sol après la rupture.
    Socle,
    /// Le morceau `MORCEAU_<n>`.
    Morceau(u8),
}

impl fmt::Display for Piece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Objet => f.write_str("objet entier"),
            Self::Socle => f.write_str(NOM_SOCLE),
            Self::Morceau(n) => f.write_str(&nom_morceau(*n)),
        }
    }
}

/// Morceau d'un objet `cassable`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MorceauDefinition {
    /// Numéro `n` de `MORCEAU_<n>`.
    pub numero: u8,
    /// Indice du nœud `MORCEAU_<n>` dans le `.glb` (`nodes[k]`) : le nœud que le rendu déplace.
    pub noeud: usize,
    /// Boîte de collision, à la place du morceau dans l'objet entier (repère du modèle).
    pub boite: Obb,
    /// Masse (kg).
    pub masse_kg: f32,
}

/// Socle d'un objet `cassable`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SocleDefinition {
    /// Indice du nœud `SOCLE` dans le `.glb`.
    pub noeud: usize,
    /// Boîte de collision qui reste après la rupture (repère du modèle), si le socle a un `-col`.
    pub boite: Option<Obb>,
}

/// Socket de lampe (`SOCK_LUMIERE`). Les réglages de la lampe viennent de la fiche ([`Fiche::lumiere`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SocketLumiere {
    /// Nom du nœud.
    pub nom: String,
    /// Indice du nœud dans le `.glb`.
    pub noeud: usize,
    /// Place de la lampe (repère du modèle).
    pub position: [f64; 3],
    /// Sens du faisceau, unitaire (repère du modèle) : −Z du nœud.
    pub direction: [f64; 3],
    /// Pièce qui porte la lampe. La lampe suit cette pièce. Toujours [`Piece::Objet`] hors de la classe `cassable`.
    pub porteur: Piece,
}

/// Définition validée d'un objet : fiche et pièces du modèle, cohérentes entre elles.
#[derive(Debug, Clone, PartialEq)]
pub struct Definition {
    /// Fiche de l'objet.
    pub fiche: Fiche,
    /// Boîte de collision de l'objet entier (repère du modèle). `Some` pour `cassable` et `mobile` ; `None` pour
    /// `fixe` (collision du monde).
    pub boite: Option<Obb>,
    /// Socle, pour un objet `cassable` qui a un nœud `SOCLE`.
    pub socle: Option<SocleDefinition>,
    /// Morceaux, triés par numéro : les mêmes numéros que [`Fiche::morceaux`]. Vide : l'objet part entier.
    pub morceaux: Vec<MorceauDefinition>,
    /// Sockets de lampe, dans l'ordre du parcours du modèle.
    pub lumieres: Vec<SocketLumiere>,
}

/// Raison du refus d'une définition.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum CauseDefinition {
    /// La fiche est refusée.
    #[error("fiche : {0}")]
    Fiche(#[from] ErreurFiche),
    /// Le `.glb` est illisible, ou il dépasse un plafond de lecture.
    #[error("modèle illisible : {0}")]
    Glb(String),
    /// Un nœud commence par `MORCEAU_` sans être un nom de morceau valide.
    #[error(
        "pièce « {0} » : nom refusé (attendu MORCEAU_<n> ou MORCEAU_<n>-col, n de 1 à {plafond}, sans zéro devant)",
        plafond = MORCEAUX_MAX
    )]
    NomMorceau(String),
    /// Deux nœuds portent le même nom de pièce ou de socket.
    #[error("pièce « {0} » : deux nœuds portent ce nom")]
    NoeudEnDouble(String),
    /// Une pièce est placée sous une autre pièce.
    #[error("pièce « {piece} » : placée sous la pièce « {parent} » (une pièce n'est jamais sous une autre)")]
    PieceImbriquee {
        /// Pièce mal placée.
        piece: Piece,
        /// Pièce au-dessus.
        parent: Piece,
    },
    /// Le nœud d'une pièce manque : morceau cité par la fiche, ou `-col` d'une pièce qui n'a pas de nœud.
    #[error("pièce « {0} » : nœud absent du modèle")]
    PieceAbsente(Piece),
    /// Le modèle a un morceau que la fiche ne cite pas.
    #[error("pièce « MORCEAU_{0} » : présente dans le modèle, absente du champ « morceaux » de la fiche")]
    MorceauNonListe(u8),
    /// Une pièce n'a pas de maillage de collision.
    #[error("pièce « {0} » : maillage de collision -col absent")]
    ColAbsent(Piece),
    /// Une pièce a plusieurs maillages de collision.
    #[error("pièce « {0} » : plusieurs maillages -col (un seul attendu)")]
    ColEnDouble(Piece),
    /// Un `-col` a trop de sommets différents.
    #[error("pièce « {0} » : -col de plus de {plafond} sommets", plafond = SOMMETS_COL_MAX)]
    ColTropDeSommets(Piece),
    /// Un `-col` n'est pas convexe.
    #[error("pièce « {0} » : -col non convexe")]
    ColNonConvexe(Piece),
    /// Un `-col` n'a pas de volume, ou le repère de son nœud est dégénéré.
    #[error("pièce « {0} » : -col sans volume (moins de 4 sommets, ou échelle nulle)")]
    ColDegenere(Piece),
    /// La boîte d'un `-col` est trop petite ou trop grande.
    #[error("pièce « {piece} » : -col de demi-longueur {demi_m} m (attendu : de {min} à {max})")]
    ColTaille {
        /// Pièce.
        piece: Piece,
        /// Demi-longueur en cause (m).
        demi_m: f64,
        /// Borne basse, comprise.
        min: f64,
        /// Borne haute, comprise.
        max: f64,
    },
    /// Le modèle a trop de sockets de lampe.
    #[error("trop de sockets SOCK_LUMIERE : {nombre} (plafond : {plafond})", plafond = LUMIERES_MAX)]
    TropDeLumieres {
        /// Nombre de sockets du modèle.
        nombre: usize,
    },
    /// Le repère d'un socket est dégénéré : le sens du faisceau est inconnu.
    #[error("pièce « {0} » : repère dégénéré (échelle nulle)")]
    SocketDegenere(String),
    /// La fiche décrit une lampe, mais le modèle ne dit pas où elle est.
    #[error("champ « lumiere » dans la fiche, mais aucun nœud SOCK_LUMIERE dans le modèle")]
    LumiereSansSocket,
}

/// Refus d'une définition. Le message donne le modèle, puis la pièce ou le champ en cause.
#[derive(Debug, Clone, PartialEq, Error)]
#[error("modèle « {modele} » : {cause}")]
pub struct ErreurDefinition {
    /// Nom du modèle (160 caractères au plus, sans caractère de contrôle).
    pub modele: String,
    /// Raison du refus.
    pub cause: CauseDefinition,
}

impl ErreurDefinition {
    fn de(modele: &str, cause: impl Into<CauseDefinition>) -> Self {
        Self {
            modele: texte_court(modele),
            cause: cause.into(),
        }
    }
}

impl Definition {
    /// Lit le modèle `glb` (octets en mémoire) et le vérifie contre `fiche`. `modele` : nom donné dans les messages.
    pub fn lire(modele: &str, fiche: Fiche, glb: &[u8]) -> Result<Self, ErreurDefinition> {
        Self::lire_flux(modele, fiche, &mut Cursor::new(glb), glb.len() as u64)
    }

    /// [`Definition::lire`] sur un flux de `taille` octets. Seuls l'en-tête, le JSON et les `-col` sont lus.
    pub fn lire_flux<R: Read + Seek>(
        modele: &str,
        fiche: Fiche,
        flux: &mut R,
        taille: u64,
    ) -> Result<Self, ErreurDefinition> {
        let classe = fiche.classe();
        let noeuds = lire_noeuds(flux, taille, &limites_glb(classe), classe != Classe::Fixe)
            .map_err(|message| ErreurDefinition::de(modele, CauseDefinition::Glb(texte_court(&message))))?;
        construire(fiche, &noeuds).map_err(|cause| ErreurDefinition::de(modele, cause))
    }

    /// Lit le modèle `chemin_glb` et sa fiche voisine (`<modele>.objet.json`). `Ok(None)` : pas de fiche, l'objet
    /// est `fixe` (Q-E1) et le modèle n'est pas ouvert. Fiche fausse, modèle illisible ou incohérent : erreur.
    pub fn lire_voisins(chemin_glb: &Path) -> Result<Option<Self>, ErreurDefinition> {
        let modele = chemin_glb
            .file_name()
            .map(|nom| nom.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Some(fiche) = lire_voisine(chemin_glb).map_err(|e| ErreurDefinition::de(&modele, e))? else {
            return Ok(None);
        };
        let lecture = |e: std::io::Error| {
            ErreurDefinition::de(
                &modele,
                CauseDefinition::Glb(format!("lecture du fichier impossible : {}", e.kind())),
            )
        };
        let fichier = File::open(chemin_glb).map_err(lecture)?;
        let taille = fichier.metadata().map_err(lecture)?.len();
        Self::lire_flux(&modele, fiche, &mut BufReader::new(fichier), taille).map(Some)
    }

    /// Classe de l'objet.
    pub const fn classe(&self) -> Classe {
        self.fiche.classe()
    }

    /// Morceau de numéro `n`.
    pub fn morceau(&self, n: u8) -> Option<&MorceauDefinition> {
        self.morceaux.iter().find(|m| m.numero == n)
    }
}

/// Plafonds de lecture du `.glb` selon la classe. Un objet `cassable` ou `mobile` est petit : peu de nœuds, et des
/// `-col` de 64 sommets au plus. Un modèle `fixe` peut être un bâtiment : plafonds du monde, `-col` non lus.
fn limites_glb(classe: Classe) -> LimitesGlb {
    let mut limites = LimitesGlb::default();
    if classe != Classe::Fixe {
        limites.noeuds = NOEUDS_MAX;
        limites.triangles = COLS_MAX * TRIANGLES_COL_MAX;
        // Un export à normales plates écrit jusqu'à 3 sommets par triangle.
        limites.sommets = 3 * limites.triangles;
    }
    limites
}

/// Pièce nommée par `nom` : `SOCLE`, `MORCEAU_<n>`, ou leur `-col`. `Ok(None)` : nœud ordinaire.
fn piece_du_nom(nom: &str) -> Result<Option<Piece>, CauseDefinition> {
    let base = nom
        .strip_suffix("-colonly")
        .or_else(|| nom.strip_suffix("-col"))
        .unwrap_or(nom);
    if base == NOM_SOCLE {
        return Ok(Some(Piece::Socle));
    }
    if nom.starts_with(PREFIXE_MORCEAU) {
        return match numero_morceau(base) {
            Some(n) => Ok(Some(Piece::Morceau(n))),
            None => Err(CauseDefinition::NomMorceau(texte_court(nom))),
        };
    }
    Ok(None)
}

/// `nom` est-il un socket de lampe ?
fn socket_lumiere(nom: &str) -> bool {
    nom.strip_prefix(NOM_SOCKET_LUMIERE)
        .is_some_and(|reste| reste.is_empty() || reste.starts_with('_'))
}

/// Applique le contrat aux nœuds du modèle (ordre du parcours : un parent est toujours avant ses enfants).
fn construire(fiche: Fiche, noeuds: &[NoeudGlb]) -> Result<Definition, CauseDefinition> {
    let cassable = fiche.classe() == Classe::Cassable;

    // 1. Pièce de chaque nœud : la sienne, sinon celle de son parent.
    let mut pieces: BTreeMap<usize, Piece> = BTreeMap::new();
    // Nœuds qui portent le nom exact d'une pièce (`SOCLE`, `MORCEAU_<n>`).
    let mut noeuds_pieces: BTreeMap<Piece, usize> = BTreeMap::new();
    // Morceaux cités par le modèle, par un nœud ou par un `-col`.
    let mut morceaux_modele: BTreeSet<u8> = BTreeSet::new();
    for noeud in noeuds {
        let heritee = noeud
            .parent
            .and_then(|p| pieces.get(&p))
            .copied()
            .unwrap_or(Piece::Objet);
        let propre = if cassable { piece_du_nom(&noeud.nom)? } else { None };
        let piece = match propre {
            None => heritee,
            Some(piece) => {
                if heritee != Piece::Objet && heritee != piece {
                    return Err(CauseDefinition::PieceImbriquee {
                        piece,
                        parent: heritee,
                    });
                }
                if let Piece::Morceau(n) = piece {
                    morceaux_modele.insert(n);
                }
                if noeud.nom == piece.to_string() && noeuds_pieces.insert(piece, noeud.indice).is_some() {
                    return Err(CauseDefinition::NoeudEnDouble(piece.to_string()));
                }
                piece
            }
        };
        pieces.insert(noeud.indice, piece);
    }
    let piece_de = |noeud: &NoeudGlb| pieces.get(&noeud.indice).copied().unwrap_or(Piece::Objet);

    // 2. Fiche et modèle citent les mêmes morceaux.
    for &n in fiche.morceaux() {
        if !noeuds_pieces.contains_key(&Piece::Morceau(n)) {
            return Err(CauseDefinition::PieceAbsente(Piece::Morceau(n)));
        }
    }
    if let Some(&n) = morceaux_modele.iter().find(|n| !fiche.morceaux().contains(n)) {
        return Err(CauseDefinition::MorceauNonListe(n));
    }

    // 3. Boîtes de collision : une par pièce au plus.
    let mut boites: BTreeMap<Piece, Obb> = BTreeMap::new();
    for noeud in noeuds {
        let Some(triangles) = &noeud.col else { continue };
        let piece = piece_de(noeud);
        let boite = boite_col(piece, noeud, triangles)?;
        if boites.insert(piece, boite).is_some() {
            return Err(CauseDefinition::ColEnDouble(piece));
        }
    }
    let boite = boites.get(&Piece::Objet).copied();
    if fiche.classe() != Classe::Fixe && boite.is_none() {
        return Err(CauseDefinition::ColAbsent(Piece::Objet));
    }
    let socle = match noeuds_pieces.get(&Piece::Socle) {
        Some(&noeud) => Some(SocleDefinition {
            noeud,
            boite: boites.get(&Piece::Socle).copied(),
        }),
        None if boites.contains_key(&Piece::Socle) => {
            return Err(CauseDefinition::PieceAbsente(Piece::Socle));
        }
        None => None,
    };

    // 4. Morceaux : boîte obligatoire, masse partagée selon le volume des boîtes (morceaux et socle).
    let volume = |o: &Obb| 8.0 * o.demi[0] * o.demi[1] * o.demi[2];
    let mut morceaux = Vec::with_capacity(fiche.morceaux().len());
    if let Comportement::Cassable { corps, .. } = &fiche.comportement {
        let mut total = socle.and_then(|s| s.boite).map_or(0.0, |o| volume(&o));
        for &n in fiche.morceaux() {
            let piece = Piece::Morceau(n);
            let boite = *boites.get(&piece).ok_or(CauseDefinition::ColAbsent(piece))?;
            total += volume(&boite);
            // Présent : vérifié à l'étape 2.
            let noeud = *noeuds_pieces
                .get(&piece)
                .ok_or(CauseDefinition::PieceAbsente(piece))?;
            morceaux.push(MorceauDefinition {
                numero: n,
                noeud,
                boite,
                masse_kg: 0.0,
            });
        }
        for morceau in &mut morceaux {
            // `total` > 0 : chaque boîte a un volume d'au moins 10⁻⁶ m³ ([`BORNES_DEMI_COL_M`]).
            let part = volume(&morceau.boite) / total;
            morceau.masse_kg = ((f64::from(corps.masse_kg) * part) as f32).max(MASSE_MIN_MORCEAU_KG);
        }
    }

    // 5. Sockets de lampe.
    let mut lumieres: Vec<SocketLumiere> = Vec::new();
    let mut nombre = 0usize;
    for noeud in noeuds.iter().filter(|n| socket_lumiere(&n.nom)) {
        nombre += 1;
        if nombre > LUMIERES_MAX {
            continue;
        }
        if lumieres.iter().any(|l| l.nom == noeud.nom) {
            return Err(CauseDefinition::NoeudEnDouble(texte_court(&noeud.nom)));
        }
        let axes = noeud
            .axes
            .ok_or_else(|| CauseDefinition::SocketDegenere(texte_court(&noeud.nom)))?;
        lumieres.push(SocketLumiere {
            nom: noeud.nom.clone(),
            noeud: noeud.indice,
            position: noeud.origine,
            direction: [-axes[2][0], -axes[2][1], -axes[2][2]],
            porteur: piece_de(noeud),
        });
    }
    if nombre > LUMIERES_MAX {
        return Err(CauseDefinition::TropDeLumieres { nombre });
    }
    if fiche.lumiere.is_some() && lumieres.is_empty() {
        return Err(CauseDefinition::LumiereSansSocket);
    }

    Ok(Definition {
        fiche,
        boite,
        socle,
        morceaux,
        lumieres,
    })
}

fn moins(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scalaire(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vectoriel(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Boîte d'un maillage `-col` : sommets comptés, enveloppe convexe vérifiée, étendue mesurée sur les axes du nœud.
fn boite_col(piece: Piece, noeud: &NoeudGlb, triangles: &[[[f64; 3]; 3]]) -> Result<Obb, CauseDefinition> {
    let axes = noeud.axes.ok_or(CauseDefinition::ColDegenere(piece))?;
    // Sommets différents. Un export écrit le même sommet plusieurs fois (une fois par face) : les coordonnées sont
    // alors égales au bit près, la transformation est la même.
    let mut sommets: Vec<[f64; 3]> = Vec::with_capacity(SOMMETS_COL_MAX);
    for p in triangles.iter().flatten() {
        if sommets.contains(p) {
            continue;
        }
        if sommets.len() == SOMMETS_COL_MAX {
            return Err(CauseDefinition::ColTropDeSommets(piece));
        }
        sommets.push(*p);
    }
    if sommets.len() < 4 {
        return Err(CauseDefinition::ColDegenere(piece));
    }
    // Convexe : tous les sommets sont du même côté du plan de chaque face. Le sens des faces ne compte pas (un
    // miroir le retourne).
    for [a, b, c] in triangles {
        let normale = vectoriel(moins(*b, *a), moins(*c, *a));
        let longueur = scalaire(normale, normale).sqrt();
        if longueur <= 1e-12 {
            continue;
        }
        let (mut devant, mut derriere) = (false, false);
        for s in &sommets {
            let distance = scalaire(normale, moins(*s, *a)) / longueur;
            devant |= distance > TOLERANCE_CONVEXE_M;
            derriere |= distance < -TOLERANCE_CONVEXE_M;
        }
        if devant && derriere {
            return Err(CauseDefinition::ColNonConvexe(piece));
        }
    }
    // Étendue sur les axes du nœud, depuis son origine (nombres petits).
    let mut centre = noeud.origine;
    let mut demi = [0.0; 3];
    for (axe, d) in axes.iter().zip(&mut demi) {
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for s in &sommets {
            let x = scalaire(moins(*s, noeud.origine), *axe);
            min = min.min(x);
            max = max.max(x);
        }
        *d = (max - min) / 2.0;
        let (borne_min, borne_max) = BORNES_DEMI_COL_M;
        if !(borne_min..=borne_max).contains(d) {
            return Err(CauseDefinition::ColTaille {
                piece,
                demi_m: *d,
                min: borne_min,
                max: borne_max,
            });
        }
        let milieu = (min + max) / 2.0;
        for (c, a) in centre.iter_mut().zip(axe) {
            *c += a * milieu;
        }
    }
    Ok(Obb { centre, axes, demi })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::fixture::{FICHE_LAMPADAIRE, MaillageFixture, ModeleFixture, boite, lampadaire};

    const MOBILE: &str = r#"{ "version": 1, "classe": "mobile", "masse_kg": 60, "materiau": "bois",
                              "reapparition_s": 600, "degats_vehicule": 0.01 }"#;
    const FIXE: &str = r#"{ "version": 1, "classe": "fixe", "materiau": "beton" }"#;
    /// Cassable sans morceau ni lampe : l'objet part entier.
    const ENTIER: &str = r#"{ "version": 1, "classe": "cassable", "masse_kg": 80, "seuil_rupture_ns": 2000,
                              "materiau": "metal", "reapparition_s": 600, "degats_vehicule": 0.02 }"#;

    fn fiche(texte: &str) -> Fiche {
        Fiche::lire(texte.as_bytes()).unwrap()
    }

    fn lire(texte_fiche: &str, modele: &ModeleFixture) -> Result<Definition, ErreurDefinition> {
        Definition::lire("essai.glb", fiche(texte_fiche), &modele.glb())
    }

    /// Cause du refus du lampadaire d'essai après la modification `change`.
    fn refus(change: impl FnOnce(&mut ModeleFixture)) -> CauseDefinition {
        let mut modele = lampadaire();
        change(&mut modele);
        lire(FICHE_LAMPADAIRE, &modele).unwrap_err().cause
    }

    fn proche(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    /// Objet simple : une racine, un visuel, un `-col`.
    fn caisse() -> ModeleFixture {
        let mut m = ModeleFixture::default();
        let racine = m.ajouter(
            "caisse",
            None,
            [0.0; 3],
            Some(boite([0.0, 0.4, 0.0], [0.3, 0.4, 0.3])),
        );
        m.ajouter(
            "caisse-col",
            Some(racine),
            [0.0; 3],
            Some(boite([0.0, 0.4, 0.0], [0.3, 0.4, 0.3])),
        );
        m
    }

    /// Sphère en facettes : `anneaux` × `secteurs` sommets, plus les deux pôles. Convexe.
    #[allow(
        clippy::disallowed_methods,
        reason = "forme d'essai : le test ne dépend pas du dernier bit de sin et de cos"
    )]
    fn sphere(anneaux: u16, secteurs: u16) -> MaillageFixture {
        let mut positions = vec![[0.0, 1.0, 0.0]];
        for a in 1..=anneaux {
            let phi = std::f32::consts::PI * f32::from(a) / f32::from(anneaux + 1);
            for s in 0..secteurs {
                let theta = std::f32::consts::TAU * f32::from(s) / f32::from(secteurs);
                positions.push([phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin()]);
            }
        }
        positions.push([0.0, -1.0, 0.0]);
        let bas = positions.len() as u16 - 1;
        let sommet = |a: u16, s: u16| 1 + (a - 1) * secteurs + s % secteurs;
        let mut indices = Vec::new();
        for s in 0..secteurs {
            indices.extend([0, sommet(1, s + 1), sommet(1, s)]);
            for a in 1..anneaux {
                indices.extend([sommet(a, s), sommet(a, s + 1), sommet(a + 1, s)]);
                indices.extend([sommet(a, s + 1), sommet(a + 1, s + 1), sommet(a + 1, s)]);
            }
            indices.extend([bas, sommet(anneaux, s), sommet(anneaux, s + 1)]);
        }
        MaillageFixture {
            positions,
            normales: Vec::new(),
            indices,
        }
    }

    /// Deux boîtes en L dans un seul maillage : pas convexe.
    fn en_l() -> MaillageFixture {
        let mut l = boite([1.0, 0.5, 0.5], [1.0, 0.5, 0.5]);
        let autre = boite([0.5, 1.0, 0.5], [0.5, 1.0, 0.5]);
        let base = l.positions.len() as u16;
        l.positions.extend(autre.positions);
        l.normales.extend(autre.normales);
        l.indices.extend(autre.indices.iter().map(|i| base + i));
        l
    }

    // ---- Modèles acceptés ----

    #[test]
    fn lampadaire_d_essai() {
        let modele = lampadaire();
        let d = lire(FICHE_LAMPADAIRE, &modele).unwrap();
        assert_eq!(d.classe(), Classe::Cassable);

        // Objet entier : boîte du mât, obstacle au repos.
        let entier = d.boite.unwrap();
        assert!(proche(entier.centre, [0.0, 4.0, 0.0]), "{entier:?}");
        assert!(proche(entier.demi, [0.2, 4.0, 0.2]), "{entier:?}");

        let socle = d.socle.unwrap();
        assert_eq!(Some(socle.noeud), modele.indice("SOCLE"));
        let boite_socle = socle.boite.unwrap();
        assert!(proche(boite_socle.centre, [0.0, 0.15, 0.0]), "{boite_socle:?}");
        assert!(proche(boite_socle.demi, [0.2, 0.15, 0.2]), "{boite_socle:?}");

        // Morceau : à sa place dans l'objet entier (nœud à 0,3 m du sol).
        assert_eq!(d.morceaux.len(), 1);
        let mat = d.morceau(1).unwrap();
        assert_eq!(Some(mat.noeud), modele.indice("MORCEAU_1"));
        assert!(proche(mat.boite.centre, [0.6, 4.15, 0.0]), "{:?}", mat.boite);
        assert!(proche(mat.boite.demi, [0.7, 3.85, 0.15]), "{:?}", mat.boite);
        assert_eq!(
            mat.boite.axes,
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        );
        // Masse : 250 kg partagés selon les volumes, 3,234 m³ (morceau) et 0,048 m³ (socle).
        assert!(
            (mat.masse_kg - 250.0 * 3.234 / 3.282).abs() < 0.01,
            "{}",
            mat.masse_kg
        );

        // Lampe : sous la tête, donc portée par le morceau ; faisceau vers le sol.
        assert_eq!(d.lumieres.len(), 1);
        let lampe = &d.lumieres[0];
        assert_eq!(lampe.nom, "SOCK_LUMIERE");
        assert_eq!(Some(lampe.noeud), modele.indice("SOCK_LUMIERE"));
        assert_eq!(lampe.porteur, Piece::Morceau(1));
        assert!(proche(lampe.position, [1.0, 7.84, 0.0]), "{lampe:?}");
        assert!(proche(lampe.direction, [0.0, -1.0, 0.0]), "{lampe:?}");
        assert_eq!(d.fiche.lumiere.unwrap().lumens, 9000.0);
    }

    /// Deux lectures du même fichier : même définition, bit à bit.
    #[test]
    fn lecture_deterministe() {
        let octets = lampadaire().glb();
        let lire = || Definition::lire("lampadaire.glb", fiche(FICHE_LAMPADAIRE), &octets).unwrap();
        assert_eq!(lire(), lire());
        assert_eq!(octets, lampadaire().glb());
    }

    /// Le `-col` d'une pièce peut être sous son nœud (`MORCEAU_1/…-col`) ou à côté (`MORCEAU_1-col`).
    #[test]
    fn col_sous_la_piece_ou_a_cote() {
        let reference = lire(FICHE_LAMPADAIRE, &lampadaire()).unwrap();

        // À côté : le `-col` passe sous la racine. Son repère change, la translation du morceau est reportée.
        let mut a_cote = lampadaire();
        let col = a_cote.indice("MORCEAU_1-col").unwrap();
        a_cote.noeuds[col].parent = Some(0);
        a_cote.noeuds[col].translation = [0.0, 0.3, 0.0];
        let d = lire(FICHE_LAMPADAIRE, &a_cote).unwrap();
        assert!(proche(
            d.morceaux[0].boite.centre,
            reference.morceaux[0].boite.centre
        ));
        assert_eq!(d.morceaux[0].masse_kg, reference.morceaux[0].masse_kg);

        // Sous la pièce, avec un nom libre : la pièce vient de l'ancêtre.
        let mut libre = lampadaire();
        let col = libre.indice("MORCEAU_1-col").unwrap();
        libre.noeuds[col].nom = "mat_et_tete-colonly".to_owned();
        assert_eq!(
            lire(FICHE_LAMPADAIRE, &libre).unwrap().morceaux,
            reference.morceaux
        );
    }

    #[test]
    fn socle_sans_col_ou_absent() {
        // Socle sans `-col` : rien ne reste en collision ; le morceau prend toute la masse.
        let mut sans_col = lampadaire();
        let col = sans_col.indice("SOCLE-col").unwrap();
        sans_col.noeuds[col].nom = "SOCLE_visuel_2".to_owned();
        let d = lire(FICHE_LAMPADAIRE, &sans_col).unwrap();
        assert_eq!(d.socle.unwrap().boite, None);
        assert_eq!(d.morceaux[0].masse_kg, 250.0);

        // Pas de nœud `SOCLE` : accepté (tout l'objet part).
        let mut sans_socle = lampadaire();
        sans_socle.noeuds.truncate(2);
        let mat = sans_socle.ajouter("MORCEAU_1", Some(0), [0.0; 3], None);
        sans_socle.ajouter(
            "MORCEAU_1-col",
            Some(mat),
            [0.0; 3],
            Some(boite([0.0, 4.0, 0.0], [0.2, 4.0, 0.2])),
        );
        sans_socle.ajouter("SOCK_LUMIERE", Some(mat), [0.0, 8.0, 0.0], None);
        let d = lire(FICHE_LAMPADAIRE, &sans_socle).unwrap();
        assert_eq!(d.socle, None);
        assert_eq!(d.morceaux[0].masse_kg, 250.0);
    }

    #[test]
    fn cassable_qui_part_entier() {
        let d = lire(ENTIER, &caisse()).unwrap();
        assert!(d.morceaux.is_empty());
        assert_eq!(d.socle, None);
        assert!(d.lumieres.is_empty());
        assert!(proche(d.boite.unwrap().demi, [0.3, 0.4, 0.3]));
    }

    #[test]
    fn mobile_un_seul_col() {
        let d = lire(MOBILE, &caisse()).unwrap();
        assert_eq!(d.classe(), Classe::Mobile);
        assert!(proche(d.boite.unwrap().centre, [0.0, 0.4, 0.0]));

        let mut sans = caisse();
        sans.noeuds.truncate(1);
        assert_eq!(
            lire(MOBILE, &sans).unwrap_err().cause,
            CauseDefinition::ColAbsent(Piece::Objet)
        );
        let mut deux = caisse();
        deux.ajouter("autre-col", Some(0), [0.0; 3], Some(boite([0.0; 3], [0.1; 3])));
        assert_eq!(
            lire(MOBILE, &deux).unwrap_err().cause,
            CauseDefinition::ColEnDouble(Piece::Objet)
        );
        // Les pièces ne comptent que pour `cassable` : le lampadaire en `mobile` a trois `-col` pour l'objet entier.
        assert_eq!(
            lire(MOBILE, &lampadaire()).unwrap_err().cause,
            CauseDefinition::ColEnDouble(Piece::Objet)
        );
    }

    /// `fixe` : les `-col` ne sont pas lus (collision du monde). Les sockets de lampe le sont.
    #[test]
    fn fixe_sans_lecture_des_cols() {
        let mut mur = ModeleFixture::default();
        let racine = mur.ajouter("applique", None, [0.0; 3], None);
        // `-col` non convexe et trop détaillé : sans effet pour `fixe`.
        mur.ajouter("applique-col", Some(racine), [0.0; 3], Some(en_l()));
        mur.ajouter("gros-col", Some(racine), [0.0; 3], Some(sphere(10, 12)));
        mur.ajouter("MORCEAU_99", Some(racine), [0.0; 3], None);
        mur.ajouter("SOCK_LUMIERE", Some(racine), [0.0, 2.5, -0.2], None);
        let d = lire(FIXE, &mur).unwrap();
        assert_eq!(d.boite, None);
        assert!(d.morceaux.is_empty());
        assert_eq!(d.lumieres.len(), 1);
        assert_eq!(d.lumieres[0].porteur, Piece::Objet);
        assert!(proche(d.lumieres[0].direction, [0.0, 0.0, -1.0]));
        assert_eq!(d.fiche.lumiere, None);
    }

    #[test]
    fn plusieurs_lampes() {
        let mut m = lampadaire();
        let tete = m.indice("tete").unwrap();
        m.ajouter("SOCK_LUMIERE_2", Some(tete), [-0.1, -0.06, 0.0], None);
        m.ajouter("SOCK_LUMIERE_PIED", Some(0), [0.0, 0.5, 0.3], None);
        // Nom voisin, pas un socket de lampe.
        m.ajouter("SOCK_LUMIEREX", Some(0), [0.0; 3], None);
        let d = lire(FICHE_LAMPADAIRE, &m).unwrap();
        let porteurs: Vec<(&str, Piece)> = d.lumieres.iter().map(|l| (l.nom.as_str(), l.porteur)).collect();
        assert_eq!(
            porteurs,
            [
                ("SOCK_LUMIERE", Piece::Morceau(1)),
                ("SOCK_LUMIERE_2", Piece::Morceau(1)),
                ("SOCK_LUMIERE_PIED", Piece::Objet),
            ]
        );
    }

    // ---- Fiche et modèle incohérents ----

    #[test]
    fn message_avec_modele_et_piece() {
        let mut modele = lampadaire();
        let mat = modele.indice("MORCEAU_1").unwrap();
        modele.noeuds[mat].nom = "mat".to_owned();
        let erreur =
            Definition::lire("lampadaire_urbain.glb", fiche(FICHE_LAMPADAIRE), &modele.glb()).unwrap_err();
        assert_eq!(erreur.modele, "lampadaire_urbain.glb");
        assert_eq!(erreur.cause, CauseDefinition::PieceAbsente(Piece::Morceau(1)));
        assert_eq!(
            erreur.to_string(),
            "modèle « lampadaire_urbain.glb » : pièce « MORCEAU_1 » : nœud absent du modèle"
        );

        let erreur = lire(MOBILE, &lampadaire()).unwrap_err();
        assert_eq!(
            erreur.to_string(),
            "modèle « essai.glb » : pièce « objet entier » : plusieurs maillages -col (un seul attendu)"
        );
    }

    #[test]
    fn morceau_de_la_fiche_absent_du_modele() {
        // Le nœud manque, son `-col` est là.
        let cause = refus(|m| {
            let mat = m.indice("MORCEAU_1").unwrap();
            m.noeuds[mat].nom = "mat".to_owned();
            let col = m.indice("MORCEAU_1-col").unwrap();
            m.noeuds[col].parent = Some(0);
        });
        assert_eq!(cause, CauseDefinition::PieceAbsente(Piece::Morceau(1)));
        // La fiche cite deux morceaux, le modèle en a un.
        let deux = FICHE_LAMPADAIRE.replace(r#"["MORCEAU_1"]"#, r#"["MORCEAU_1", "MORCEAU_2"]"#);
        assert_eq!(
            lire(&deux, &lampadaire()).unwrap_err().cause,
            CauseDefinition::PieceAbsente(Piece::Morceau(2))
        );
    }

    #[test]
    fn morceau_du_modele_absent_de_la_fiche() {
        let cause = refus(|m| {
            let vitre = m.ajouter("MORCEAU_2", Some(0), [0.0; 3], None);
            m.ajouter(
                "MORCEAU_2-col",
                Some(vitre),
                [0.0; 3],
                Some(boite([0.0; 3], [0.1; 3])),
            );
        });
        assert_eq!(cause, CauseDefinition::MorceauNonListe(2));
        // Un `-col` seul suffit à citer le morceau.
        let cause = refus(|m| {
            m.ajouter(
                "MORCEAU_7-col",
                Some(0),
                [0.0; 3],
                Some(boite([0.0; 3], [0.1; 3])),
            );
        });
        assert_eq!(cause, CauseDefinition::MorceauNonListe(7));
        // Fiche sans morceau, modèle avec.
        assert_eq!(
            lire(ENTIER, &lampadaire()).unwrap_err().cause,
            CauseDefinition::MorceauNonListe(1)
        );
    }

    #[test]
    fn noms_de_pieces_refuses() {
        for nom in [
            "MORCEAU_01",
            "MORCEAU_0",
            "MORCEAU_33",
            "MORCEAU_1.001",
            "MORCEAU_1_LOD1",
            "MORCEAU_",
            "MORCEAU_1-col.001",
            "MORCEAU_x-col",
        ] {
            let cause = refus(|m| {
                m.ajouter(nom, Some(0), [0.0; 3], None);
            });
            assert_eq!(cause, CauseDefinition::NomMorceau(nom.to_owned()), "{nom}");
        }
        // Casse différente, ou autre préfixe : nœud ordinaire, accepté.
        for nom in ["morceau_2", "Morceau_2", "SOCLE.001", "SOCLE_LOD1", "XMORCEAU_2"] {
            let mut m = lampadaire();
            m.ajouter(nom, Some(0), [0.0; 3], None);
            assert!(lire(FICHE_LAMPADAIRE, &m).is_ok(), "{nom}");
        }
    }

    #[test]
    fn piece_en_double() {
        let cause = refus(|m| {
            m.ajouter("MORCEAU_1", Some(0), [0.0; 3], None);
        });
        assert_eq!(cause, CauseDefinition::NoeudEnDouble("MORCEAU_1".to_owned()));
        let cause = refus(|m| {
            m.ajouter("SOCLE", Some(0), [0.0; 3], None);
        });
        assert_eq!(cause, CauseDefinition::NoeudEnDouble("SOCLE".to_owned()));
        // Même nom sous la pièce elle-même.
        let cause = refus(|m| {
            let mat = m.indice("MORCEAU_1").unwrap();
            m.ajouter("MORCEAU_1", Some(mat), [0.0; 3], None);
        });
        assert_eq!(cause, CauseDefinition::NoeudEnDouble("MORCEAU_1".to_owned()));
        let cause = refus(|m| {
            m.ajouter("SOCK_LUMIERE", Some(0), [0.0; 3], None);
        });
        assert_eq!(cause, CauseDefinition::NoeudEnDouble("SOCK_LUMIERE".to_owned()));
    }

    #[test]
    fn piece_sous_une_autre_piece() {
        let cause = refus(|m| {
            let mat = m.indice("MORCEAU_1").unwrap();
            let socle = m.indice("SOCLE").unwrap();
            m.noeuds[mat].parent = Some(socle);
        });
        assert_eq!(
            cause,
            CauseDefinition::PieceImbriquee {
                piece: Piece::Morceau(1),
                parent: Piece::Socle
            }
        );
        // `-col` d'une pièce rangé sous une autre, même loin dessous.
        let cause = refus(|m| {
            let col = m.indice("SOCLE-col").unwrap();
            let tete = m.indice("tete").unwrap();
            m.noeuds[col].parent = Some(tete);
        });
        assert_eq!(
            cause,
            CauseDefinition::PieceImbriquee {
                piece: Piece::Socle,
                parent: Piece::Morceau(1)
            }
        );
    }

    #[test]
    fn col_absent_ou_en_double() {
        let cause = refus(|m| {
            let col = m.indice("MORCEAU_1-col").unwrap();
            m.noeuds[col].maillage = None;
        });
        assert_eq!(cause, CauseDefinition::ColAbsent(Piece::Morceau(1)));
        let cause = refus(|m| {
            let col = m.indice("lampadaire_fixture-col").unwrap();
            m.noeuds[col].nom = "lampadaire_fixture_col".to_owned();
        });
        assert_eq!(cause, CauseDefinition::ColAbsent(Piece::Objet));
        let cause = refus(|m| {
            let tete = m.indice("tete").unwrap();
            m.ajouter(
                "lanterne-col",
                Some(tete),
                [0.0; 3],
                Some(boite([0.0; 3], [0.1; 3])),
            );
        });
        assert_eq!(cause, CauseDefinition::ColEnDouble(Piece::Morceau(1)));
        let cause = refus(|m| {
            let socle = m.indice("SOCLE").unwrap();
            m.ajouter(
                "SOCLE-colonly",
                Some(socle),
                [0.0; 3],
                Some(boite([0.0; 3], [0.1; 3])),
            );
        });
        assert_eq!(cause, CauseDefinition::ColEnDouble(Piece::Socle));
        // `SOCLE-col` sans nœud `SOCLE`.
        let cause = refus(|m| {
            let socle = m.indice("SOCLE").unwrap();
            m.noeuds[socle].nom = "pied".to_owned();
            let col = m.indice("SOCLE-col").unwrap();
            m.noeuds[col].parent = Some(0);
        });
        assert_eq!(cause, CauseDefinition::PieceAbsente(Piece::Socle));
    }

    #[test]
    fn col_non_convexe_ou_trop_detaille() {
        let avec_col = |maillage: MaillageFixture| {
            refus(|m| {
                let col = m.indice("MORCEAU_1-col").unwrap();
                m.noeuds[col].maillage = Some(maillage);
            })
        };
        assert_eq!(
            avec_col(en_l()),
            CauseDefinition::ColNonConvexe(Piece::Morceau(1))
        );
        // 5 × 12 + 2 = 62 sommets : accepté. 6 × 12 + 2 = 74 : refusé.
        let mut m = lampadaire();
        let col = m.indice("MORCEAU_1-col").unwrap();
        m.noeuds[col].maillage = Some(sphere(5, 12));
        let d = lire(FICHE_LAMPADAIRE, &m).unwrap();
        assert!(proche(d.morceaux[0].boite.centre, [0.0, 0.3, 0.0]));
        assert!(proche(d.morceaux[0].boite.demi, [1.0, 1.0, 1.0]));
        assert_eq!(
            avec_col(sphere(6, 12)),
            CauseDefinition::ColTropDeSommets(Piece::Morceau(1))
        );
        // Très détaillé : refusé par le plafond de lecture, avant tout calcul.
        assert!(matches!(avec_col(sphere(120, 120)), CauseDefinition::Glb(_)));
    }

    #[test]
    fn col_sans_volume_ou_hors_bornes() {
        let avec_col = |maillage: MaillageFixture| {
            refus(|m| {
                let col = m.indice("SOCLE-col").unwrap();
                m.noeuds[col].maillage = Some(maillage);
            })
        };
        // Un seul triangle.
        let triangle = MaillageFixture {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            normales: Vec::new(),
            indices: vec![0, 1, 2],
        };
        assert_eq!(avec_col(triangle), CauseDefinition::ColDegenere(Piece::Socle));
        // Plaque sans épaisseur.
        assert!(matches!(
            avec_col(boite([0.0; 3], [0.2, 0.0, 0.2])),
            CauseDefinition::ColTaille {
                piece: Piece::Socle,
                ..
            }
        ));
        // 60 m de côté.
        let cause = avec_col(boite([0.0; 3], [30.0, 0.2, 0.2]));
        assert_eq!(
            cause.to_string(),
            "pièce « SOCLE » : -col de demi-longueur 30 m (attendu : de 0.005 à 25)"
        );
        // Échelle nulle sur le nœud du `-col`.
        let cause = refus(|m| {
            let col = m.indice("SOCLE-col").unwrap();
            m.noeuds[col].echelle = [1.0, 0.0, 1.0];
        });
        assert_eq!(cause, CauseDefinition::ColDegenere(Piece::Socle));
    }

    /// Un `-col` tourné : la boîte suit les axes du nœud, elle reste serrée.
    #[test]
    fn col_tourne_boite_serree() {
        let mut m = caisse();
        let col = m.indice("caisse-col").unwrap();
        // Quart de tour autour de Z : X du nœud → Y du modèle.
        m.noeuds[col].rotation = [
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        ];
        m.noeuds[col].maillage = Some(boite([1.0, 0.0, 0.0], [1.0, 0.1, 0.2]));
        let d = lire(MOBILE, &m).unwrap();
        let b = d.boite.unwrap();
        assert!(proche(b.centre, [0.0, 1.0, 0.0]), "{b:?}");
        assert!(proche(b.demi, [1.0, 0.1, 0.2]), "{b:?}");
        assert!(proche(b.axes[0], [0.0, 1.0, 0.0]), "{b:?}");
    }

    #[test]
    fn lampes_refusees() {
        // La fiche décrit une lampe, le modèle n'a pas de socket.
        let cause = refus(|m| {
            let socket = m.indice("SOCK_LUMIERE").unwrap();
            m.noeuds[socket].nom = "lampe".to_owned();
        });
        assert_eq!(cause, CauseDefinition::LumiereSansSocket);
        let cause = refus(|m| {
            let socket = m.indice("SOCK_LUMIERE").unwrap();
            m.noeuds[socket].echelle = [1.0, 1.0, 0.0];
        });
        assert_eq!(cause, CauseDefinition::SocketDegenere("SOCK_LUMIERE".to_owned()));
        // 8 sockets : accepté. 9 : refusé.
        let avec = |nombre: usize| {
            let mut m = lampadaire();
            for i in 1..nombre {
                m.ajouter(&format!("SOCK_LUMIERE_{i}"), Some(0), [0.0; 3], None);
            }
            lire(FICHE_LAMPADAIRE, &m)
        };
        assert_eq!(avec(LUMIERES_MAX).unwrap().lumieres.len(), LUMIERES_MAX);
        assert_eq!(
            avec(LUMIERES_MAX + 1).unwrap_err().cause,
            CauseDefinition::TropDeLumieres {
                nombre: LUMIERES_MAX + 1
            }
        );
        // Socket sans champ `lumiere` : accepté (valeurs par défaut de la table des lampadaires).
        let sans_champ = FICHE_LAMPADAIRE.replace(
            r#""lumiere": { "lumens": 9000, "portee_m": 30, "demi_angle_rad": 1.0 }"#,
            r#""lumiere": null"#,
        );
        let d = lire(&sans_champ, &lampadaire()).unwrap();
        assert_eq!(d.fiche.lumiere, None);
        assert_eq!(d.lumieres.len(), 1);
    }

    // ---- Modèles piégés ----

    #[test]
    fn modele_illisible() {
        for octets in [&b""[..], b"pas un glb", &[0xFF; 64]] {
            let erreur = Definition::lire("piege.glb", fiche(FICHE_LAMPADAIRE), octets).unwrap_err();
            assert!(matches!(erreur.cause, CauseDefinition::Glb(_)), "{erreur}");
            assert!(
                erreur
                    .to_string()
                    .starts_with("modèle « piege.glb » : modèle illisible : ")
            );
        }
        // Fichier coupé au milieu du bloc binaire.
        let entier = lampadaire().glb();
        let coupe = &entier[..entier.len() - 40];
        assert!(matches!(
            Definition::lire("coupe.glb", fiche(FICHE_LAMPADAIRE), coupe)
                .unwrap_err()
                .cause,
            CauseDefinition::Glb(_)
        ));
    }

    /// 10 000 morceaux (menace M2) : refus par le plafond de nœuds, sans rien construire.
    #[test]
    fn dix_mille_morceaux() {
        let mut m = lampadaire();
        for i in 0..10_000 {
            m.ajouter(&format!("MORCEAU_{}", i % 32 + 1), Some(0), [0.0; 3], None);
        }
        assert!(matches!(
            lire(FICHE_LAMPADAIRE, &m).unwrap_err().cause,
            CauseDefinition::Glb(_)
        ));
        // Sous le plafond de nœuds : refusé au premier nom en double.
        let mut m = lampadaire();
        for i in 0..1_000 {
            m.ajouter(&format!("MORCEAU_{}", i % 32 + 1), Some(0), [0.0; 3], None);
        }
        assert_eq!(
            lire(FICHE_LAMPADAIRE, &m).unwrap_err().cause,
            CauseDefinition::NoeudEnDouble("MORCEAU_1".to_owned())
        );
    }

    /// Un nom venu du fichier ne passe pas tel quel dans le message : borné, sans caractère de contrôle.
    #[test]
    fn message_borne() {
        let cause = refus(|m| {
            m.ajouter(
                &format!("MORCEAU_1\n[ERREUR] faux journal {}", "A".repeat(400)),
                Some(0),
                [0.0; 3],
                None,
            );
        });
        let message = cause.to_string();
        assert!(matches!(cause, CauseDefinition::NomMorceau(_)));
        assert!(!message.contains('\n'), "{message}");
        assert!(message.chars().count() < 400, "{message}");
        let erreur = Definition::lire(&"x".repeat(4000), fiche(FICHE_LAMPADAIRE), b"").unwrap_err();
        assert!(erreur.modele.chars().count() <= 161);
    }

    /// Petit balayage déterministe : des octets changés au hasard ne font jamais paniquer la lecture.
    #[test]
    fn octets_quelconques_sans_panique() {
        let base = lampadaire().glb();
        let mut graine = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..2000 {
            let mut octets = base.clone();
            for _ in 0..4 {
                graine ^= graine << 13;
                graine ^= graine >> 7;
                graine ^= graine << 17;
                let i = (graine % octets.len() as u64) as usize;
                octets[i] = (graine >> 32) as u8;
            }
            let _ = Definition::lire("hasard.glb", fiche(FICHE_LAMPADAIRE), &octets);
        }
    }

    // ---- Fichiers ----

    /// Dossier temporaire propre à un test, supprimé à la fin.
    struct Dossier(std::path::PathBuf);

    impl Dossier {
        fn nouveau(nom: &str) -> Self {
            let chemin =
                std::env::temp_dir().join(format!("mcf_destruction_def_{}_{nom}", std::process::id()));
            let _ = std::fs::remove_dir_all(&chemin);
            std::fs::create_dir_all(&chemin).unwrap();
            Self(chemin)
        }
    }

    impl Drop for Dossier {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn fichiers_voisins() {
        let dossier = Dossier::nouveau("voisins");
        let glb = dossier.0.join("lampadaire_fixture.glb");
        // Pas de fiche : `None`, même si le modèle n'existe pas (il n'est pas ouvert).
        assert_eq!(Definition::lire_voisins(&glb), Ok(None));

        // Fiche sans modèle.
        std::fs::write(crate::chemin_fiche(&glb), FICHE_LAMPADAIRE).unwrap();
        let erreur = Definition::lire_voisins(&glb).unwrap_err();
        assert_eq!(erreur.modele, "lampadaire_fixture.glb");
        assert!(matches!(erreur.cause, CauseDefinition::Glb(_)), "{erreur}");

        // Fiche et modèle : même définition que la lecture en mémoire.
        let octets = lampadaire().glb();
        std::fs::write(&glb, &octets).unwrap();
        let lue = Definition::lire_voisins(&glb).unwrap().unwrap();
        assert_eq!(
            lue,
            Definition::lire("lampadaire_fixture.glb", fiche(FICHE_LAMPADAIRE), &octets).unwrap()
        );

        // Fiche fausse : erreur de fiche, avec le modèle dans le message.
        std::fs::write(crate::chemin_fiche(&glb), FICHE_LAMPADAIRE.replace("250", "1e9")).unwrap();
        let erreur = Definition::lire_voisins(&glb).unwrap_err();
        assert!(
            matches!(
                erreur.cause,
                CauseDefinition::Fiche(ErreurFiche::HorsBornes { .. })
            ),
            "{erreur}"
        );
        assert!(
            erreur
                .to_string()
                .starts_with("modèle « lampadaire_fixture.glb » : fiche : champ « masse_kg »"),
            "{erreur}"
        );
    }
}

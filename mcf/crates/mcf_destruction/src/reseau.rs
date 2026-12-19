//! Réseau de la destruction (`destruction.md` § 4.5, « Plan de l'étape 7 ») : trames d'octets et règles.
//!
//! Le module ne connaît aucun transport. Il donne des **trames d'octets** bornées et leur lecteur strict. Le jeu
//! porte chaque trame dans un message de son protocole :
//!
//! | Trame | Sens | Canal demandé au jeu |
//! |---|---|---|
//! | [`Trames::fiable`] | serveur → client | fiable et **ordonné** |
//! | [`Trames::poses`] | serveur → client | non fiable, séquencé |
//! | [`Trames::effets`] | serveur → client | non fiable |
//! | [`DEMANDE`] | client → serveur | fiable |
//!
//! ```text
//! // Serveur, à chaque pas fixe, après `publier` :
//! diffusion.placer_client(client, position)?;                       // quand le joueur bouge
//! diffusion.apres_pas(tick, &publication, &table, corps.poses_eveillees());
//! diffusion.trames(client, &table, &mut trames)?;                   // par client ; trame vide = rien à envoyer
//! // Serveur, à la réception d'un message de client :
//! diffusion.recevoir(client, octets, tick)?;                        // la table n'est pas un paramètre
//! // Client :
//! recepteur.recevoir(octets)?;                                      // les 3 trames du serveur
//! if let Some(demande) = recepteur.demande(tick) { /* envoyer */ }
//! ```
//!
//! Règles :
//! - **Le serveur seul décide.** Le client envoie un seul message, [`DEMANDE`] (2 octets, sans contenu). Il
//!   n'existe aucun message de dégât, de rupture ni de pose du client. [`Diffusion::recevoir`] ne reçoit pas la
//!   table : un message de client ne peut pas la changer.
//! - **Version** ([`Version::remplace`]) : le client applique un état seulement s'il remplace l'état connu.
//!   Doublon et ancien état : ignorés et comptés. Les compteurs peuvent reboucler.
//! - **Trames bornées** : une trame par canal, par client et par tick ; [`TRAME_MAX`] octets au plus ;
//!   [`ETATS_PAR_TICK`] états, [`RESUMES_PAR_TICK`] résumés, [`POSES_PAR_TICK`] poses, [`EFFETS_PAR_TICK`] effets.
//! - **Deux zones** autour du client, en cellules de [`CELLULE_M`] : la zone proche ([`RAYON_PROCHE`], état
//!   complet, poses, effets) et la zone du résumé ([`RAYON_RESUME`] par défaut : identifiant, génération, cassé
//!   ou retiré). Le client ne montre donc pas la copie intacte d'un objet cassé au loin. Rien n'est envoyé au-delà.
//! - **File bornée et fusionnée par `Id`** : la file d'un client garde des identifiants ([`FILE_MAX`]). L'état
//!   est lu dans la table à l'envoi : le dernier état remplace toujours. File pleine : elle est vidée et la zone
//!   est parcourue de nouveau, avec un balayage. Rien n'est perdu.
//! - **Balayage** : `DebutBalayage` marque les lignes du client ; un état reçu retire la marque ;
//!   `FinBalayage` supprime les lignes encore marquées (objets remis entre-temps).
//! - **Limite de débit** : le serveur lit un message par client et par tick, et accepte une demande par
//!   [`DELAI_DEMANDE_TICKS`]. Les refus sont comptés par client ([`Diffusion::refus`]).
//! - **Lecture stricte** (données **non fiables**, des deux côtés) : taille vérifiée avant toute lecture, version
//!   du protocole, codes connus, nombres bornés, aucun octet en trop. Une trame non valide est refusée en entier,
//!   sans effet. Aucune allocation ne dépend d'un nombre lu dans une trame.
//!
//! Format (petit-boutiste). En-tête de trame : type (u8), version du protocole (u8), tick (u32), nombre (u8).
//!
//! ```text
//! Fiable : opérations
//!   Zone          = 1, cellule du client (2 × i16), rayon du résumé (u8)
//!   DebutBalayage = 2
//!   FinBalayage   = 3
//!   Etat          = 4, id (u64), generation (u16), revision (u16), cellule (2 × i16), etat (u8),
//!                   si cassé : origine de l'objet (x et z en mètres dans la cellule, 2 × u8 ; y en mètres, i16),
//!                   nom court de l'objet : place (u16 ; 0xFFFF : aucun) et génération de la place (u8),
//!                   nombre de pièces (1 à 32), puis par pièce, numéros croissants : numero (u8),
//!                   code (u8 : 0 libre, 1 endormi, 2 retiré, 3 endormi en position absolue), pose si endormi
//!   Resumes       = 5, cellule (2 × i16), nombre (u8), puis par objet : id (u64), generation (u16), etat (u8)
//! Poses  : par pose : nom court de l'objet (place u16 et génération u8, donnés par son état),
//!          numero (u8 ; bit 7 : position absolue), pose quantifiée
//! Effets : par effet : id (u64), generation (u16), point du choc (3 × i32, mm), impulsion (f32)
//! Nom court : le serveur donne une place par vie d'un objet (identifiant et génération). La génération de la
//!   place avance d'un à chaque reprise de la place (modulo 256). Une pose dont la génération n'est pas celle de
//!   la ligne du client est ignorée et comptée : la pose d'un nouvel objet, arrivée avant son état, ne bouge
//!   jamais une pièce de l'ancien objet de la place.
//! Pose quantifiée : position en millimètres, relative à l'origine de l'objet (3 × i16, ± 32,767 m, 12 octets
//!   avec la rotation) ou absolue au-delà (3 × i32, 18 octets) ; rotation sur 6 octets, « 3 plus petites
//!   composantes » (2 bits pour la plus grande, 3 × 15 bits)
//! ```

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    f64::consts::SQRT_2,
    mem,
    ops::Bound::{Excluded, Unbounded},
};

use mcf_carte::Id;
use thiserror::Error;

use crate::{
    etat::{
        EtatMorceau, EtatObjet, Evenement, LIGNES_MAX, Ligne, PoseMorceau, Publication, TableEtats, Version,
    },
    fiche::MORCEAUX_MAX,
};

/// Version du protocole des trames. Une autre valeur est refusée.
pub const VERSION_PROTOCOLE: u8 = 1;
/// Taille maximale d'une trame (octets).
pub const TRAME_MAX: usize = 1_200;
/// Nombre maximal d'opérations dans une trame fiable.
pub const OPERATIONS_PAR_TRAME: usize = 64;
/// Nombre maximal d'états complets (objet cassé ou intact) par client et par tick.
pub const ETATS_PAR_TICK: usize = 16;
/// Nombre maximal de résumés (objet lointain) par client et par tick.
pub const RESUMES_PAR_TICK: usize = 64;
/// Nombre maximal de poses par client et par tick.
pub const POSES_PAR_TICK: usize = 32;
/// Nombre maximal d'effets par client et par tick. Le reste est perdu et compté.
pub const EFFETS_PAR_TICK: usize = 8;
/// Nombre maximal d'identifiants dans la file d'un client.
pub const FILE_MAX: usize = 1_024;
/// Nombre maximal de clients.
pub const CLIENTS_MAX: usize = 1_024;
/// Côté d'une cellule de la zone d'intérêt (m).
pub const CELLULE_M: f64 = 100.0;
/// Rayon de la zone proche, en cellules : carré de 5 × 5 cellules, 200 à 300 m autour du client.
pub const RAYON_PROCHE: u8 = 2;
/// Rayon par défaut de la zone du résumé, en cellules : 1 000 à 1 100 m autour du client.
pub const RAYON_RESUME: u8 = 10;
/// Plus grand rayon de la zone du résumé, en cellules.
pub const RAYON_RESUME_MAX: u8 = 20;
/// Délai entre deux demandes d'état acceptées d'un même client (ticks) : 5 s à 30 Hz.
pub const DELAI_DEMANDE_TICKS: u64 = 150;
/// Nombre maximal de marques d'objet intact gardées par le client.
pub const INTACTS_MAX: usize = 4_096;
/// Nombre maximal d'effets en attente de lecture chez le client.
pub const EFFETS_EN_ATTENTE_MAX: usize = 64;
/// Nombre maximal de poses lues par pas par le serveur. Le reste est perdu et compté.
pub const POSES_DU_PAS_MAX: usize = 4_096;
/// Nombre maximal d'objets modifiés en attente de lecture chez le client. Au-delà : « tout a changé ».
pub const MODIFIES_MAX: usize = 4_096;
/// Le seul message d'un client : la demande de l'état de sa zone.
pub const DEMANDE: [u8; 2] = [TYPE_DEMANDE, VERSION_PROTOCOLE];

const TYPE_FIABLE: u8 = 1;
const TYPE_POSES: u8 = 2;
const TYPE_EFFETS: u8 = 3;
const TYPE_DEMANDE: u8 = 4;

const OP_ZONE: u8 = 1;
const OP_DEBUT_BALAYAGE: u8 = 2;
const OP_FIN_BALAYAGE: u8 = 3;
const OP_ETAT: u8 = 4;
const OP_RESUMES: u8 = 5;

const PIECE_LIBRE: u8 = 0;
/// Pièce endormie, position relative à l'origine de l'objet.
const PIECE_ENDORMIE: u8 = 1;
const PIECE_RETIREE: u8 = 2;
/// Pièce endormie, position absolue (à plus de 32 m de l'origine de l'objet).
const PIECE_ENDORMIE_ABSOLUE: u8 = 3;
/// Bit de l'octet du numéro, dans la trame des poses : la position est absolue.
const POSE_ABSOLUE: u8 = 0x80;

const RESUME_CASSE: u8 = 1;
const RESUME_RETIRE: u8 = 2;

/// Taille de l'en-tête d'une trame.
const ENTETE: usize = 7;
/// Place du nombre dans l'en-tête.
const PLACE_NOMBRE: usize = 6;
/// Plus grande taille d'une pose dans la trame des poses (position absolue). Position relative : 16 octets.
const TAILLE_POSE: usize = 22;
/// Nom court absent : les poses de l'objet ne sont pas envoyées.
const SANS_NOM: u16 = u16::MAX;

/// Nom court d'une vie d'un objet cassé (identifiant et génération), dans la trame des poses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NomCourt {
    /// Place : 0 à 65 534. Deux objets cassés connus du serveur n'ont jamais la même place.
    place: u16,
    /// Génération de la place : elle avance d'un à chaque reprise de la place par le serveur (modulo 256). Le
    /// client refuse une pose dont la génération n'est pas celle de sa ligne ([`Recepteur::appliquer_pose`]).
    generation: u8,
}
/// Taille d'un effet dans la trame des effets.
const TAILLE_EFFET: usize = 26;
/// Taille d'un objet dans une opération `Resumes`.
const TAILLE_RESUME: usize = 11;
/// Taille de l'en-tête d'une opération `Resumes`.
const ENTETE_RESUMES: usize = 6;
/// Nombre maximal d'effets récents gardés par le client pour refuser un doublon.
const EFFETS_VUS_MAX: usize = 256;
/// Pas de la quantification d'une composante de rotation (15 bits).
const ROTATION_PAS: f64 = 32_767.0;
/// Somme maximale des carrés des 3 plus petites composantes d'un quaternion unitaire, avec la marge du pas.
const ROTATION_SOMME_MAX: f64 = 0.7501;
/// Plus grande position quantifiable (mm).
const POSITION_MAX_MM: f64 = 2_147_483_000.0;

const _: () = assert!(ENTETE + POSES_PAR_TICK * TAILLE_POSE <= TRAME_MAX);
const _: () = assert!(ENTETE + EFFETS_PAR_TICK * TAILLE_EFFET <= TRAME_MAX);
const _: () = assert!(RESUMES_PAR_TICK <= u8::MAX as usize && OPERATIONS_PAR_TRAME <= u8::MAX as usize);

/// Cellule de la zone d'intérêt : carré de [`CELLULE_M`] de côté dans le plan XZ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cellule {
    /// Indice sur X.
    pub x: i16,
    /// Indice sur Z.
    pub z: i16,
}

impl Cellule {
    /// Cellule du point (`x`, `z`) du monde (m). `None` : valeur non finie. Hors des bornes : cellule du bord.
    pub fn de(x: f64, z: f64) -> Option<Self> {
        if !(x.is_finite() && z.is_finite()) {
            return None;
        }
        let indice = |v: f64| {
            (v / CELLULE_M)
                .floor()
                .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
        };
        Some(Self {
            x: indice(x),
            z: indice(z),
        })
    }

    /// Distance à `autre`, en cellules : le plus grand écart des deux axes.
    pub fn distance(self, autre: Self) -> i32 {
        let dx = (i32::from(self.x) - i32::from(autre.x)).abs();
        let dz = (i32::from(self.z) - i32::from(autre.z)).abs();
        dx.max(dz)
    }
}

/// Cellules du carré de rayon `rayon` autour de `centre`, dans un ordre fixe.
fn cellules_zone(centre: Cellule, rayon: u8) -> impl Iterator<Item = Cellule> {
    let r = i32::from(rayon);
    (-r..=r).flat_map(move |dx| {
        (-r..=r).filter_map(move |dz| {
            Some(Cellule {
                x: i16::try_from(i32::from(centre.x) + dx).ok()?,
                z: i16::try_from(i32::from(centre.z) + dz).ok()?,
            })
        })
    })
}

/// Refus d'une trame. La trame est refusée en entier : rien ne change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ErreurTrame {
    /// La taille de la trame n'est pas permise.
    #[error("trame de {0} octets : taille refusée")]
    Taille(usize),
    /// La trame finit avant la fin de son contenu.
    #[error("trame coupée")]
    Coupee,
    /// Le type de la trame n'est pas attendu ici.
    #[error("type de trame {0} refusé")]
    Type(u8),
    /// La version du protocole n'est pas [`VERSION_PROTOCOLE`].
    #[error("version du protocole {0} refusée (attendue : {attendue})", attendue = VERSION_PROTOCOLE)]
    VersionProtocole(u8),
    /// Un nombre d'éléments est nul ou dépasse sa borne.
    #[error("nombre refusé : {0}")]
    Nombre(&'static str),
    /// Un code n'est pas connu.
    #[error("code refusé : {champ} = {valeur}")]
    Code {
        /// Champ lu.
        champ: &'static str,
        /// Valeur lue.
        valeur: u8,
    },
    /// Une valeur n'est pas permise.
    #[error("valeur refusée : {0}")]
    Valeur(&'static str),
    /// Des octets restent après la fin du contenu.
    #[error("octets en trop après la fin de la trame")]
    OctetsEnTrop,
    /// Une opération porte une cellule hors de la zone annoncée.
    #[error("opération hors de la zone annoncée")]
    HorsZone,
}

/// Refus d'un ordre donné à [`Diffusion`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ErreurReseau {
    /// Le client n'est pas connu.
    #[error("client inconnu")]
    ClientInconnu,
    /// Le client est déjà présent.
    #[error("client déjà présent")]
    ClientPresent,
    /// Le nombre de clients a atteint [`CLIENTS_MAX`].
    #[error("trop de clients (plafond : {plafond})", plafond = CLIENTS_MAX)]
    TropDeClients,
    /// La position donnée n'est pas finie.
    #[error("position du client non finie")]
    Position,
    /// Le client a déjà envoyé un message pendant ce tick.
    #[error("plus d'un message du client pendant le même tick")]
    TropDeMessages,
    /// Le client a demandé l'état trop tôt après sa demande d'avant.
    #[error("demande d'état refusée : {reste} ticks à attendre")]
    DemandeTropTot {
        /// Ticks à attendre.
        reste: u64,
    },
    /// La trame du client n'est pas valide.
    #[error(transparent)]
    Trame(#[from] ErreurTrame),
}

/// Choc d'une rupture, pour le son et les éclats du client. Perdable : il ne change aucun état.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffetChoc {
    /// Objet.
    pub id: Id,
    /// Génération de la ligne née de la rupture.
    pub generation: u16,
    /// Tick du serveur, sur 32 bits.
    pub tick: u32,
    /// Point du choc, repère du monde (m).
    pub position: [f64; 3],
    /// Impulsion du choc (N·s).
    pub impulsion_ns: f32,
}

/// Graine des éclats d'une rupture : la même pour tous les clients, sans octet sur le réseau (SplitMix64).
pub const fn graine_effet(id: Id, generation: u16) -> u64 {
    let mut x = id.0 ^ ((generation as u64) << 48) ^ 0x9E37_79B9_7F4A_7C15;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// La génération `a` est-elle plus récente que `b` (comparaison circulaire de [`Version::remplace`]) ?
const fn generation_plus_recente(a: u16, b: u16) -> bool {
    Version {
        generation: a,
        revision: 0,
    }
    .remplace(Version {
        generation: b,
        revision: 0,
    })
}

/// Le tick `a` est-il plus récent que `b` (écart circulaire de 1 à 2³¹ − 1) ?
const fn tick_plus_recent(a: u32, b: u32) -> bool {
    let ecart = a.wrapping_sub(b);
    ecart != 0 && ecart < 0x8000_0000
}

fn plus(compteur: &mut u64) {
    *compteur = compteur.saturating_add(1);
}

// ---------------------------------------------------------------------------------------------------------
// Quantification
// ---------------------------------------------------------------------------------------------------------

/// Position en millimètres. `None` : valeur non finie ou hors de ± 2 147 km.
fn quantifier_position(position: [f64; 3]) -> Option<[i32; 3]> {
    let mut sortie = [0; 3];
    for (q, x) in sortie.iter_mut().zip(position) {
        let mm = (x * 1_000.0).round();
        // Une valeur non finie rend la comparaison fausse : elle est refusée aussi.
        if mm.abs() <= POSITION_MAX_MM {
            *q = mm as i32;
        } else {
            return None;
        }
    }
    Some(sortie)
}

fn position_de(q: [i32; 3]) -> [f64; 3] {
    q.map(|mm| f64::from(mm) / 1_000.0)
}

/// Rotation sur 47 bits : indice de la plus grande composante, puis les 3 autres sur 15 bits. `None` : valeur
/// non finie ou quaternion nul.
fn quantifier_rotation(rotation: [f32; 4]) -> Option<u64> {
    let q = rotation.map(f64::from);
    let norme2: f64 = q.iter().map(|x| x * x).sum();
    if !norme2.is_finite() || norme2 < 1e-12 {
        return None;
    }
    let norme = norme2.sqrt();
    let mut grande = 0;
    for (i, x) in q.iter().enumerate() {
        if x.abs() > q[grande].abs() {
            grande = i;
        }
    }
    // `q` et `−q` sont la même rotation : la plus grande composante devient positive.
    let signe = if q[grande] < 0.0 { -1.0 } else { 1.0 };
    let mut bits = grande as u64;
    for (i, x) in q.iter().enumerate() {
        if i != grande {
            let v = x * signe / norme;
            let pas = ((v * SQRT_2 + 1.0) * 0.5 * ROTATION_PAS)
                .round()
                .clamp(0.0, ROTATION_PAS);
            bits = (bits << 15) | pas as u64;
        }
    }
    Some(bits)
}

/// Quaternion unitaire de ces 47 bits. `None` : bit en trop, ou composantes qui ne sont pas celles d'un
/// quaternion unitaire.
fn rotation_de(bits: u64) -> Option<[f32; 4]> {
    if bits >> 47 != 0 {
        return None;
    }
    let grande = (bits >> 45) as usize;
    let mut q = [0.0_f64; 4];
    let mut somme = 0.0;
    let mut decalages = [30_u32, 15, 0].into_iter();
    for (i, x) in q.iter_mut().enumerate() {
        if i != grande {
            let pas = (bits >> decalages.next()?) & 0x7FFF;
            *x = (pas as f64 / ROTATION_PAS * 2.0 - 1.0) / SQRT_2;
            somme += *x * *x;
        }
    }
    if somme > ROTATION_SOMME_MAX {
        return None;
    }
    q[grande] = (1.0 - somme).sqrt();
    Some(q.map(|x| x as f32))
}

// ---------------------------------------------------------------------------------------------------------
// Écriture et lecture
// ---------------------------------------------------------------------------------------------------------

fn ecrire_entete(sortie: &mut Vec<u8>, genre: u8, tick: u64) {
    sortie.clear();
    sortie.push(genre);
    sortie.push(VERSION_PROTOCOLE);
    // Le tick passe sur 32 bits : le client compare en circulaire.
    sortie.extend_from_slice(&(tick as u32).to_le_bytes());
    sortie.push(0);
}

fn ecrire_cellule(sortie: &mut Vec<u8>, cellule: Cellule) {
    sortie.extend_from_slice(&cellule.x.to_le_bytes());
    sortie.extend_from_slice(&cellule.z.to_le_bytes());
}

fn ecrire_position(sortie: &mut Vec<u8>, position: [i32; 3]) {
    for x in position {
        sortie.extend_from_slice(&x.to_le_bytes());
    }
}

/// Position quantifiée d'une pose, au millimètre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PositionQ {
    /// Écart à l'origine de l'objet : 3 × i16, ± 32,767 m.
    Relative([i16; 3]),
    /// Position du monde : 3 × i32.
    Absolue([i32; 3]),
}

/// Pose quantifiée : 12 octets (position relative) ou 18 octets (position absolue).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PoseQ {
    position: PositionQ,
    /// Rotation sur 47 bits.
    rotation: u64,
}

/// Origine des positions relatives d'un objet (mm) : un point entier proche de l'objet, le même pour le serveur
/// et le client. `x` et `z` : mètres dans la cellule (0 à 99). `y` : mètres.
fn origine_mm(cellule: Cellule, x: u8, z: u8, y: i16) -> [i64; 3] {
    [
        (i64::from(cellule.x) * 100 + i64::from(x)) * 1_000,
        i64::from(y) * 1_000,
        (i64::from(cellule.z) * 100 + i64::from(z)) * 1_000,
    ]
}

/// Origine de l'objet de cette ligne, pour la trame : le centre de sa boîte intacte, ramené au mètre. Rend
/// (`x`, `z`, `y`) de [`origine_mm`].
fn origine_de(ligne: &Ligne, cellule: Cellule) -> (u8, u8, i16) {
    let centre = ligne.boite_intacte.centre;
    let dans_cellule =
        |v: f64, indice: i16| (v.floor() - f64::from(indice) * CELLULE_M).clamp(0.0, 99.0) as u8;
    let y = centre[1].round().clamp(f64::from(i16::MIN), f64::from(i16::MAX));
    (
        dans_cellule(centre[0], cellule.x),
        dans_cellule(centre[2], cellule.z),
        y as i16,
    )
}

/// Quantifie une pose. La position est relative à `origine` si l'écart tient sur 16 bits (± 32,767 m), sinon
/// elle est absolue. `None` : pose non quantifiable.
fn quantifier_pose(pose: &PoseMorceau, origine: [i64; 3]) -> Option<PoseQ> {
    let absolue = quantifier_position(pose.position)?;
    let rotation = quantifier_rotation(pose.rotation)?;
    let mut relative = [0_i16; 3];
    let mut tient = true;
    for ((ecart, a), o) in relative.iter_mut().zip(absolue).zip(origine) {
        match i16::try_from(i64::from(a) - o) {
            Ok(valeur) => *ecart = valeur,
            Err(_) => tient = false,
        }
    }
    let position = if tient {
        PositionQ::Relative(relative)
    } else {
        PositionQ::Absolue(absolue)
    };
    Some(PoseQ { position, rotation })
}

/// Écrit une pose quantifiée : 12 ou 18 octets.
fn ecrire_pose(sortie: &mut Vec<u8>, pose: &PoseQ) {
    match pose.position {
        PositionQ::Relative(ecart) => {
            for x in ecart {
                sortie.extend_from_slice(&x.to_le_bytes());
            }
        }
        PositionQ::Absolue(position) => ecrire_position(sortie, position),
    }
    sortie.extend_from_slice(&pose.rotation.to_le_bytes()[..6]);
}

/// Position du monde (m) d'une position quantifiée.
fn position_monde(position: PositionQ, origine: [i64; 3]) -> [f64; 3] {
    match position {
        PositionQ::Relative(ecart) => {
            let mut monde = [0.0; 3];
            for ((m, e), o) in monde.iter_mut().zip(ecart).zip(origine) {
                *m = (o + i64::from(e)) as f64 / 1_000.0;
            }
            monde
        }
        PositionQ::Absolue(q) => position_de(q),
    }
}

/// Écrit l'opération `Etat` de l'objet `id` : son état dans la table, maintenant. `false` : état non
/// descriptible ; l'appelant retire ce qui est écrit. `nom` : nom court de l'objet ([`Repere::nom`]).
fn ecrire_etat(
    sortie: &mut Vec<u8>,
    id: Id,
    cellule: Cellule,
    nom: Option<NomCourt>,
    table: &TableEtats,
) -> bool {
    let version = table.version(id);
    sortie.push(OP_ETAT);
    sortie.extend_from_slice(&id.0.to_le_bytes());
    sortie.extend_from_slice(&version.generation.to_le_bytes());
    sortie.extend_from_slice(&version.revision.to_le_bytes());
    ecrire_cellule(sortie, cellule);
    let Some(ligne) = table.ligne(id) else {
        sortie.push(EtatObjet::Intact.code());
        return true;
    };
    sortie.push(EtatObjet::Casse.code());
    let (x, z, y) = origine_de(ligne, cellule);
    sortie.push(x);
    sortie.push(z);
    sortie.extend_from_slice(&y.to_le_bytes());
    let (place, generation) = nom.map_or((SANS_NOM, 0), |n| (n.place, n.generation));
    sortie.extend_from_slice(&place.to_le_bytes());
    sortie.push(generation);
    let origine = origine_mm(cellule, x, z, y);
    let nombre = ligne.morceaux.len();
    if nombre == 0 || nombre > MORCEAUX_MAX {
        return false;
    }
    sortie.push(nombre as u8);
    for (numero, etat) in &ligne.morceaux {
        sortie.push(*numero);
        match etat {
            EtatMorceau::Libre => sortie.push(PIECE_LIBRE),
            EtatMorceau::Endormi(pose) => {
                let Some(pose) = quantifier_pose(pose, origine) else {
                    return false;
                };
                sortie.push(match pose.position {
                    PositionQ::Relative(_) => PIECE_ENDORMIE,
                    PositionQ::Absolue(_) => PIECE_ENDORMIE_ABSOLUE,
                });
                ecrire_pose(sortie, &pose);
            }
            EtatMorceau::Retire => sortie.push(PIECE_RETIREE),
        }
    }
    true
}

/// Toutes les pièces de la ligne sont-elles retirées du monde ?
fn tout_retire(ligne: &Ligne) -> bool {
    ligne.morceaux.values().all(|m| *m == EtatMorceau::Retire)
}

fn ecrire_resume(sortie: &mut Vec<u8>, id: Id, ligne: &Ligne) {
    sortie.extend_from_slice(&id.0.to_le_bytes());
    sortie.extend_from_slice(&ligne.generation.to_le_bytes());
    sortie.push(if tout_retire(ligne) {
        RESUME_RETIRE
    } else {
        RESUME_CASSE
    });
}

/// Lecteur borné : chaque lecture vérifie la place qui reste.
struct Lecteur<'a> {
    octets: &'a [u8],
}

impl Lecteur<'_> {
    fn prendre<const N: usize>(&mut self) -> Result<[u8; N], ErreurTrame> {
        let (tete, reste) = self.octets.split_first_chunk::<N>().ok_or(ErreurTrame::Coupee)?;
        self.octets = reste;
        Ok(*tete)
    }

    fn u8(&mut self) -> Result<u8, ErreurTrame> {
        Ok(self.prendre::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, ErreurTrame> {
        Ok(u16::from_le_bytes(self.prendre()?))
    }

    fn u32(&mut self) -> Result<u32, ErreurTrame> {
        Ok(u32::from_le_bytes(self.prendre()?))
    }

    fn u64(&mut self) -> Result<u64, ErreurTrame> {
        Ok(u64::from_le_bytes(self.prendre()?))
    }

    fn cellule(&mut self) -> Result<Cellule, ErreurTrame> {
        Ok(Cellule {
            x: i16::from_le_bytes(self.prendre()?),
            z: i16::from_le_bytes(self.prendre()?),
        })
    }

    fn position(&mut self) -> Result<[f64; 3], ErreurTrame> {
        let mut q = [0; 3];
        for x in &mut q {
            *x = i32::from_le_bytes(self.prendre()?);
        }
        Ok(position_de(q))
    }

    /// Pose quantifiée : position relative (3 × i16) ou absolue (3 × i32), puis rotation.
    fn pose(&mut self, relative: bool) -> Result<(PositionQ, [f32; 4]), ErreurTrame> {
        let position = if relative {
            let mut ecart = [0; 3];
            for x in &mut ecart {
                *x = i16::from_le_bytes(self.prendre()?);
            }
            PositionQ::Relative(ecart)
        } else {
            let mut q = [0; 3];
            for x in &mut q {
                *x = i32::from_le_bytes(self.prendre()?);
            }
            PositionQ::Absolue(q)
        };
        let six = self.prendre::<6>()?;
        let mut huit = [0; 8];
        huit[..6].copy_from_slice(&six);
        let rotation = rotation_de(u64::from_le_bytes(huit)).ok_or(ErreurTrame::Valeur("rotation"))?;
        Ok((position, rotation))
    }

    fn numero(&mut self) -> Result<u8, ErreurTrame> {
        let numero = self.u8()?;
        if usize::from(numero) > MORCEAUX_MAX {
            return Err(ErreurTrame::Valeur("numéro de pièce"));
        }
        Ok(numero)
    }

    fn fin(&self) -> Result<(), ErreurTrame> {
        if self.octets.is_empty() {
            Ok(())
        } else {
            Err(ErreurTrame::OctetsEnTrop)
        }
    }
}

/// Lit l'en-tête d'une trame du type `genre`. Rend le tick, le nombre et le lecteur de la suite.
fn lire_entete(octets: &[u8], genre: u8) -> Result<(u32, usize, Lecteur<'_>), ErreurTrame> {
    if octets.len() > TRAME_MAX {
        return Err(ErreurTrame::Taille(octets.len()));
    }
    let mut lecteur = Lecteur { octets };
    let lu = lecteur.u8()?;
    if lu != genre {
        return Err(ErreurTrame::Type(lu));
    }
    let version = lecteur.u8()?;
    if version != VERSION_PROTOCOLE {
        return Err(ErreurTrame::VersionProtocole(version));
    }
    let tick = lecteur.u32()?;
    let nombre = usize::from(lecteur.u8()?);
    Ok((tick, nombre, lecteur))
}

/// État d'un objet lu dans une trame. Taille fixe : aucune allocation.
#[derive(Debug, Clone, Copy)]
struct EtatRecu {
    id: Id,
    version: Version,
    cellule: Cellule,
    /// Origine des positions relatives de l'objet (mm). Objet intact : zéro.
    origine: [i64; 3],
    /// Nom court de l'objet dans la trame des poses.
    nom: Option<NomCourt>,
    /// Nombre de pièces. 0 : objet intact.
    nombre: usize,
    pieces: [(u8, EtatMorceau); MORCEAUX_MAX],
}

/// Opération d'une trame fiable.
#[derive(Debug, Clone, Copy)]
enum Operation<'a> {
    Zone {
        centre: Cellule,
        rayon: u8,
    },
    DebutBalayage,
    FinBalayage,
    Etat(&'a EtatRecu),
    Resume {
        id: Id,
        generation: u16,
        cellule: Cellule,
        retire: bool,
    },
}

fn lire_etat(lecteur: &mut Lecteur<'_>) -> Result<EtatRecu, ErreurTrame> {
    let id = Id(lecteur.u64()?);
    let version = Version {
        generation: lecteur.u16()?,
        revision: lecteur.u16()?,
    };
    let cellule = lecteur.cellule()?;
    let code = lecteur.u8()?;
    let etat = EtatObjet::depuis_code(code).ok_or(ErreurTrame::Code {
        champ: "état de l'objet",
        valeur: code,
    })?;
    let mut recu = EtatRecu {
        id,
        version,
        cellule,
        origine: [0; 3],
        nom: None,
        nombre: 0,
        pieces: [(0, EtatMorceau::Libre); MORCEAUX_MAX],
    };
    match etat {
        EtatObjet::Intact => {
            if version.revision != 0 {
                return Err(ErreurTrame::Valeur("révision d'un objet intact"));
            }
        }
        EtatObjet::Casse => {
            let (x, z) = (lecteur.u8()?, lecteur.u8()?);
            let y = i16::from_le_bytes(lecteur.prendre()?);
            if x > 99 || z > 99 {
                return Err(ErreurTrame::Valeur("origine de l'objet"));
            }
            recu.origine = origine_mm(cellule, x, z, y);
            let (place, generation) = (lecteur.u16()?, lecteur.u8()?);
            if place == SANS_NOM && generation != 0 {
                return Err(ErreurTrame::Valeur("génération d'un nom court absent"));
            }
            recu.nom = (place != SANS_NOM).then_some(NomCourt { place, generation });
            let nombre = usize::from(lecteur.u8()?);
            if nombre == 0 || nombre > MORCEAUX_MAX {
                return Err(ErreurTrame::Nombre("pièces d'un objet"));
            }
            let mut precedent = None;
            for piece in recu.pieces.iter_mut().take(nombre) {
                let numero = lecteur.numero()?;
                if precedent.is_some_and(|p| numero <= p) {
                    return Err(ErreurTrame::Valeur("ordre des pièces"));
                }
                precedent = Some(numero);
                let code = lecteur.u8()?;
                let etat = match code {
                    PIECE_LIBRE => EtatMorceau::Libre,
                    PIECE_ENDORMIE | PIECE_ENDORMIE_ABSOLUE => {
                        let (position, rotation) = lecteur.pose(code == PIECE_ENDORMIE)?;
                        EtatMorceau::Endormi(PoseMorceau {
                            position: position_monde(position, recu.origine),
                            rotation,
                        })
                    }
                    PIECE_RETIREE => EtatMorceau::Retire,
                    valeur => {
                        return Err(ErreurTrame::Code {
                            champ: "état de la pièce",
                            valeur,
                        });
                    }
                };
                *piece = (numero, etat);
            }
            recu.nombre = nombre;
        }
    }
    Ok(recu)
}

/// Lit une trame fiable en entier et donne chaque opération à `f`, avec le tick de la trame. Rend la première
/// erreur, du lecteur ou de `f`.
fn lire_fiable(
    octets: &[u8],
    f: &mut dyn FnMut(u32, &Operation<'_>) -> Result<(), ErreurTrame>,
) -> Result<(), ErreurTrame> {
    let (tick, nombre, mut lecteur) = lire_entete(octets, TYPE_FIABLE)?;
    if nombre == 0 || nombre > OPERATIONS_PAR_TRAME {
        return Err(ErreurTrame::Nombre("opérations"));
    }
    let mut etats = 0;
    let mut resumes = 0;
    for _ in 0..nombre {
        match lecteur.u8()? {
            OP_ZONE => {
                let centre = lecteur.cellule()?;
                let rayon = lecteur.u8()?;
                if !(RAYON_PROCHE..=RAYON_RESUME_MAX).contains(&rayon) {
                    return Err(ErreurTrame::Valeur("rayon du résumé"));
                }
                f(tick, &Operation::Zone { centre, rayon })?;
            }
            OP_DEBUT_BALAYAGE => f(tick, &Operation::DebutBalayage)?,
            OP_FIN_BALAYAGE => f(tick, &Operation::FinBalayage)?,
            OP_ETAT => {
                etats += 1;
                if etats > ETATS_PAR_TICK {
                    return Err(ErreurTrame::Nombre("états"));
                }
                let etat = lire_etat(&mut lecteur)?;
                f(tick, &Operation::Etat(&etat))?;
            }
            OP_RESUMES => {
                let cellule = lecteur.cellule()?;
                let groupe = usize::from(lecteur.u8()?);
                resumes += groupe;
                if groupe == 0 || resumes > RESUMES_PAR_TICK {
                    return Err(ErreurTrame::Nombre("résumés"));
                }
                for _ in 0..groupe {
                    let id = Id(lecteur.u64()?);
                    let generation = lecteur.u16()?;
                    let retire = match lecteur.u8()? {
                        RESUME_CASSE => false,
                        RESUME_RETIRE => true,
                        valeur => {
                            return Err(ErreurTrame::Code {
                                champ: "état du résumé",
                                valeur,
                            });
                        }
                    };
                    f(
                        tick,
                        &Operation::Resume {
                            id,
                            generation,
                            cellule,
                            retire,
                        },
                    )?;
                }
            }
            valeur => {
                return Err(ErreurTrame::Code {
                    champ: "opération",
                    valeur,
                });
            }
        }
    }
    lecteur.fin()
}

// ---------------------------------------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------------------------------------

/// Dernière pose connue d'une pièce libre.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PoseLibre {
    pose: PoseMorceau,
    /// Tick de la trame de cette pose. `None` : pose du sommeil d'avant, gardée au réveil.
    tick: Option<u32>,
}

/// Ce que le client sait d'un objet cassé.
#[derive(Debug, Clone, PartialEq)]
pub struct LigneClient {
    /// Génération de la ligne du serveur.
    pub generation: u16,
    /// Révision de l'état complet. `None` : objet de la zone du résumé, connu sans ses pièces.
    pub revision: Option<u16>,
    /// Cellule de l'objet.
    pub cellule: Cellule,
    /// Toutes les pièces sont retirées du monde : il reste le socle seul.
    pub retire: bool,
    /// Pièces détachées, triées par numéro. Vide pour un objet de la zone du résumé.
    pub morceaux: BTreeMap<u8, EtatMorceau>,
    poses: BTreeMap<u8, PoseLibre>,
    /// Origine des positions relatives des poses de l'objet (mm).
    origine: [i64; 3],
    /// Nom court de l'objet dans la trame des poses (place et génération), donné par son dernier état complet.
    nom: Option<NomCourt>,
    /// Tick de la trame du dernier état appliqué.
    tick_etat: u32,
    /// Marque du balayage : la ligne attend sa confirmation.
    douteuse: bool,
}

impl LigneClient {
    /// Version de l'état complet. `None` : objet de la zone du résumé.
    pub fn version(&self) -> Option<Version> {
        self.revision.map(|revision| Version {
            generation: self.generation,
            revision,
        })
    }
}

/// Résultat de la lecture d'une trame valide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Recu {
    /// Éléments appliqués (états, résumés, poses, effets).
    pub appliques: u32,
    /// Éléments ignorés : doublon, ancienne version, objet inconnu.
    pub ignores: u32,
}

/// Compteurs du client, depuis sa création. Ils saturent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompteursRecepteur {
    /// Trames refusées en entier.
    pub trames_refusees: u64,
    /// États et résumés appliqués.
    pub etats_appliques: u64,
    /// États et résumés ignorés (doublon, ancienne version).
    pub etats_ignores: u64,
    /// Poses appliquées.
    pub poses_appliquees: u64,
    /// Poses ignorées.
    pub poses_ignorees: u64,
    /// Effets gardés pour le rendu.
    pub effets_recus: u64,
    /// Effets ignorés (doublon, ancienne génération, attente pleine).
    pub effets_ignores: u64,
    /// États refusés parce que le client a atteint son plafond de lignes.
    pub refus_plein: u64,
}

/// Objets dont l'état a changé chez le client, pour le rendu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Modifies {
    /// Trop de changements : le rendu relit tous les objets.
    pub tout: bool,
    /// Objets modifiés, triés par `Id`.
    pub objets: Vec<Id>,
}

/// État de la destruction vu par un client. Il lit les trames du serveur.
#[derive(Debug, Clone, Default)]
pub struct Recepteur {
    /// Cellule du client et rayon du résumé, annoncés par le serveur.
    zone: Option<(Cellule, u8)>,
    lignes: BTreeMap<Id, LigneClient>,
    /// Objet de chaque place de nom court reçue. Une entrée peut être périmée : la ligne garde son nom (place et
    /// génération), et les deux doivent s'accorder ([`Recepteur::appliquer_pose`]). Une entrée n'est jamais
    /// retirée : la table est bornée par la taille de la place, 65 535 entrées au plus. Une place mène à une
    /// seule ligne ([`Recepteur::nommer`]).
    noms: BTreeMap<u16, Id>,
    /// Marques des objets remis : génération de la table à la remise, cellule.
    intacts: BTreeMap<Id, (u16, Cellule)>,
    effets: Vec<EffetChoc>,
    effets_vus: BTreeMap<Id, u16>,
    modifies: BTreeSet<Id>,
    tout_modifie: bool,
    demande_requise: bool,
    derniere_demande: Option<u64>,
    compteurs: CompteursRecepteur,
}

fn noter(modifies: &mut BTreeSet<Id>, tout: &mut bool, id: Id) {
    if *tout {
        return;
    }
    if modifies.len() >= MODIFIES_MAX && !modifies.contains(&id) {
        modifies.clear();
        *tout = true;
    } else {
        modifies.insert(id);
    }
}

impl Recepteur {
    /// Client neuf : tous les objets sont dans l'état de la carte.
    pub fn new() -> Self {
        Self::default()
    }

    /// Cellule du client et rayon du résumé, annoncés par le serveur. `None` : pas encore annoncés.
    pub const fn zone(&self) -> Option<(Cellule, u8)> {
        self.zone
    }

    /// Nombre d'objets cassés connus.
    pub fn len(&self) -> usize {
        self.lignes.len()
    }

    /// Aucun objet cassé connu.
    pub fn is_empty(&self) -> bool {
        self.lignes.is_empty()
    }

    /// État de l'objet `id`. Un objet inconnu est dans l'état de la carte.
    pub fn etat(&self, id: Id) -> EtatObjet {
        if self.lignes.contains_key(&id) {
            EtatObjet::Casse
        } else {
            EtatObjet::Intact
        }
    }

    /// Ce que le client sait de l'objet `id`. `None` : objet intact.
    pub fn ligne(&self, id: Id) -> Option<&LigneClient> {
        self.lignes.get(&id)
    }

    /// Objets cassés connus, triés par `Id`.
    pub fn lignes(&self) -> impl Iterator<Item = (Id, &LigneClient)> {
        self.lignes.iter().map(|(id, ligne)| (*id, ligne))
    }

    /// Pose de la pièce `numero` de l'objet `id` : pose finale d'une pièce endormie, dernière pose reçue d'une
    /// pièce libre. `None` : pièce inconnue, retirée, ou libre sans pose reçue (elle est à la place de l'objet).
    pub fn pose(&self, id: Id, numero: u8) -> Option<PoseMorceau> {
        let ligne = self.lignes.get(&id)?;
        match ligne.morceaux.get(&numero)? {
            EtatMorceau::Endormi(pose) => Some(*pose),
            EtatMorceau::Libre => ligne.poses.get(&numero).map(|p| p.pose),
            EtatMorceau::Retire => None,
        }
    }

    /// Compteurs depuis la création.
    pub const fn compteurs(&self) -> CompteursRecepteur {
        self.compteurs
    }

    /// Rend les effets reçus depuis l'appel d'avant, et les oublie.
    pub fn prendre_effets(&mut self) -> Vec<EffetChoc> {
        mem::take(&mut self.effets)
    }

    /// Rend les objets modifiés depuis l'appel d'avant, et les oublie.
    pub fn prendre_modifies(&mut self) -> Modifies {
        Modifies {
            tout: mem::take(&mut self.tout_modifie),
            objets: mem::take(&mut self.modifies).into_iter().collect(),
        }
    }

    /// Rend la trame [`DEMANDE`] à envoyer au serveur, si une trame fiable a été refusée et si
    /// [`DELAI_DEMANDE_TICKS`] sépare cette demande de la demande d'avant. `tick` : horloge du client.
    pub fn demande(&mut self, tick: u64) -> Option<[u8; 2]> {
        if !self.demande_requise {
            return None;
        }
        if self
            .derniere_demande
            .is_some_and(|d| tick.saturating_sub(d) < DELAI_DEMANDE_TICKS)
        {
            return None;
        }
        self.derniere_demande = Some(tick);
        Some(DEMANDE)
    }

    /// Lit une trame du serveur (fiable, poses ou effets). Une trame non valide est refusée en entier : rien
    /// ne change, sauf le compteur des trames refusées.
    pub fn recevoir(&mut self, octets: &[u8]) -> Result<Recu, ErreurTrame> {
        let genre = octets.first().copied();
        let resultat = if octets.len() > TRAME_MAX {
            Err(ErreurTrame::Taille(octets.len()))
        } else {
            match genre {
                None => Err(ErreurTrame::Coupee),
                Some(TYPE_FIABLE) => self.recevoir_fiable(octets),
                Some(TYPE_POSES) => self.recevoir_poses(octets),
                Some(TYPE_EFFETS) => self.recevoir_effets(octets),
                Some(autre) => Err(ErreurTrame::Type(autre)),
            }
        };
        if resultat.is_err() {
            plus(&mut self.compteurs.trames_refusees);
            // Une trame fiable perdue : l'état du client n'est plus sûr.
            if genre == Some(TYPE_FIABLE) {
                self.demande_requise = true;
            }
        }
        resultat
    }

    fn recevoir_fiable(&mut self, octets: &[u8]) -> Result<Recu, ErreurTrame> {
        // Passe 1 : la trame est lue et contrôlée en entier. Rien ne change.
        let mut zone = self.zone;
        lire_fiable(octets, &mut |_, operation| {
            match *operation {
                Operation::Zone { centre, rayon } => zone = Some((centre, rayon)),
                Operation::DebutBalayage | Operation::FinBalayage => {}
                Operation::Etat(etat) => {
                    let (centre, rayon) = zone.ok_or(ErreurTrame::HorsZone)?;
                    // Objet intact : toute la zone. Objet cassé avec ses pièces : zone proche seulement.
                    let maximum = if etat.nombre == 0 { rayon } else { RAYON_PROCHE };
                    if etat.cellule.distance(centre) > i32::from(maximum) {
                        return Err(ErreurTrame::HorsZone);
                    }
                }
                Operation::Resume { cellule, .. } => {
                    let (centre, rayon) = zone.ok_or(ErreurTrame::HorsZone)?;
                    let distance = cellule.distance(centre);
                    if distance <= i32::from(RAYON_PROCHE) || distance > i32::from(rayon) {
                        return Err(ErreurTrame::HorsZone);
                    }
                }
            }
            Ok(())
        })?;
        // Passe 2 : la trame est valide, elle est appliquée.
        let mut recu = Recu::default();
        lire_fiable(octets, &mut |tick, operation| {
            self.appliquer(tick, operation, &mut recu);
            Ok(())
        })?;
        Ok(recu)
    }

    fn appliquer(&mut self, tick: u32, operation: &Operation<'_>, recu: &mut Recu) {
        let applique = match *operation {
            Operation::Zone { centre, rayon } => {
                self.changer_zone(centre, rayon);
                return;
            }
            Operation::DebutBalayage => {
                for ligne in self.lignes.values_mut() {
                    ligne.douteuse = true;
                }
                self.demande_requise = false;
                return;
            }
            Operation::FinBalayage => {
                let Self {
                    lignes,
                    modifies,
                    tout_modifie,
                    ..
                } = self;
                lignes.retain(|id, ligne| {
                    if ligne.douteuse {
                        noter(modifies, tout_modifie, *id);
                    }
                    !ligne.douteuse
                });
                return;
            }
            Operation::Etat(etat) => self.appliquer_etat(etat, tick),
            Operation::Resume {
                id,
                generation,
                cellule,
                retire,
            } => self.appliquer_resume(id, generation, cellule, retire, tick),
        };
        if applique {
            recu.appliques += 1;
            plus(&mut self.compteurs.etats_appliques);
        } else {
            recu.ignores += 1;
            plus(&mut self.compteurs.etats_ignores);
        }
    }

    /// Nouvelle zone : le client oublie les objets sortis de la zone du résumé, et les pièces des objets sortis
    /// de la zone proche.
    fn changer_zone(&mut self, centre: Cellule, rayon: u8) {
        self.zone = Some((centre, rayon));
        let Self {
            lignes,
            intacts,
            modifies,
            tout_modifie,
            ..
        } = self;
        lignes.retain(|id, ligne| {
            let distance = ligne.cellule.distance(centre);
            if distance > i32::from(rayon) {
                noter(modifies, tout_modifie, *id);
                return false;
            }
            if distance > i32::from(RAYON_PROCHE) && ligne.revision.is_some() {
                ligne.revision = None;
                ligne.morceaux.clear();
                ligne.poses.clear();
                noter(modifies, tout_modifie, *id);
            }
            true
        });
        intacts.retain(|_, (_, cellule)| cellule.distance(centre) <= i32::from(rayon));
    }

    fn noter(&mut self, id: Id) {
        noter(&mut self.modifies, &mut self.tout_modifie, id);
    }

    fn garder_intact(&mut self, id: Id, generation: u16, cellule: Cellule) {
        if self.intacts.len() >= INTACTS_MAX && !self.intacts.contains_key(&id) {
            self.intacts.pop_first();
        }
        self.intacts.insert(id, (generation, cellule));
    }

    /// Applique un état complet (objet intact, ou objet cassé avec ses pièces). `false` : ignoré.
    fn appliquer_etat(&mut self, etat: &EtatRecu, tick: u32) -> bool {
        let intact = etat.nombre == 0;
        let generation = etat.version.generation;
        if let Some(ligne) = self.lignes.get_mut(&etat.id) {
            let accepte = if intact {
                // La remise avance la génération de la table : elle est plus récente que la ligne.
                generation_plus_recente(generation, ligne.generation)
            } else {
                match ligne.version() {
                    Some(connue) => etat.version.remplace(connue),
                    // Un état complet remplace le résumé de la même génération.
                    None => !generation_plus_recente(ligne.generation, generation),
                }
            };
            if !accepte {
                // Le même état une seconde fois confirme la ligne pour le balayage. Il peut porter un autre nom
                // court (diffusion reprise depuis la table) : le nom ne fait pas partie de l'état, le plus récent vaut.
                if !intact && ligne.version() == Some(etat.version) {
                    ligne.douteuse = false;
                    if ligne.nom != etat.nom && !tick_plus_recent(ligne.tick_etat, tick) {
                        ligne.nom = etat.nom;
                        if let Some(nom) = etat.nom {
                            self.nommer(nom, etat.id);
                        }
                    }
                }
                return false;
            }
        } else if let Some(&(marque, _)) = self.intacts.get(&etat.id) {
            let accepte = if intact {
                generation_plus_recente(generation, marque)
            } else {
                // Une ligne née après la remise porte la génération de la remise, ou une plus récente.
                !generation_plus_recente(marque, generation)
            };
            if !accepte {
                return false;
            }
        }
        if intact {
            if self.lignes.remove(&etat.id).is_some() {
                self.noter(etat.id);
            }
            self.garder_intact(etat.id, generation, etat.cellule);
            return true;
        }
        let ancienne = self.lignes.remove(&etat.id);
        if ancienne.is_none() && self.lignes.len() >= LIGNES_MAX {
            plus(&mut self.compteurs.refus_plein);
            return false;
        }
        self.intacts.remove(&etat.id);
        // Les poses reçues valent encore pour la même vie de l'objet.
        let meme_vie = ancienne.as_ref().filter(|a| a.generation == generation);
        let mut morceaux = BTreeMap::new();
        let mut poses = BTreeMap::new();
        for &(numero, morceau) in &etat.pieces[..etat.nombre] {
            morceaux.insert(numero, morceau);
            if morceau != EtatMorceau::Libre {
                continue;
            }
            let Some(avant) = meme_vie else { continue };
            if let Some(pose) = avant.poses.get(&numero) {
                poses.insert(numero, *pose);
            } else if let Some(EtatMorceau::Endormi(pose)) = avant.morceaux.get(&numero) {
                // Pièce réveillée : elle part de sa pose de sommeil.
                poses.insert(
                    numero,
                    PoseLibre {
                        pose: *pose,
                        tick: None,
                    },
                );
            }
        }
        let retire = morceaux.values().all(|m| *m == EtatMorceau::Retire);
        self.lignes.insert(
            etat.id,
            LigneClient {
                generation,
                revision: Some(etat.version.revision),
                cellule: etat.cellule,
                retire,
                morceaux,
                poses,
                origine: etat.origine,
                nom: etat.nom,
                tick_etat: tick,
                douteuse: false,
            },
        );
        if let Some(nom) = etat.nom {
            self.nommer(nom, etat.id);
        }
        self.noter(etat.id);
        true
    }

    /// Donne le nom court `nom` à l'objet `id`. Si une autre ligne porte encore cette place, elle perd son nom :
    /// le serveur a repris la place pour un autre objet, et une place mène à une seule ligne. Cette ligne
    /// reprend un nom avec son prochain état complet.
    fn nommer(&mut self, nom: NomCourt, id: Id) {
        if let Some(ancien) = self.noms.insert(nom.place, id)
            && ancien != id
            && let Some(ligne) = self.lignes.get_mut(&ancien)
            && ligne.nom.is_some_and(|n| n.place == nom.place)
        {
            ligne.nom = None;
        }
    }

    /// Applique le résumé d'un objet cassé de la zone du résumé. `false` : ignoré.
    fn appliquer_resume(
        &mut self,
        id: Id,
        generation: u16,
        cellule: Cellule,
        retire: bool,
        tick: u32,
    ) -> bool {
        if let Some(ligne) = self.lignes.get_mut(&id) {
            if ligne.generation == generation {
                ligne.douteuse = false;
                // Dans une même vie, une pièce retirée ne revient pas : « retiré » remplace « cassé », jamais
                // l'inverse.
                if ligne.revision.is_none() && retire && !ligne.retire {
                    ligne.retire = true;
                    self.noter(id);
                    return true;
                }
                return false;
            }
            if !generation_plus_recente(generation, ligne.generation) {
                return false;
            }
        } else if let Some(&(marque, _)) = self.intacts.get(&id)
            && generation_plus_recente(marque, generation)
        {
            return false;
        }
        if !self.lignes.contains_key(&id) && self.lignes.len() >= LIGNES_MAX {
            plus(&mut self.compteurs.refus_plein);
            return false;
        }
        self.intacts.remove(&id);
        self.lignes.insert(
            id,
            LigneClient {
                generation,
                revision: None,
                cellule,
                retire,
                morceaux: BTreeMap::new(),
                poses: BTreeMap::new(),
                origine: [0; 3],
                nom: None,
                tick_etat: tick,
                douteuse: false,
            },
        );
        self.noter(id);
        true
    }

    fn recevoir_poses(&mut self, octets: &[u8]) -> Result<Recu, ErreurTrame> {
        let (tick, nombre, mut lecteur) = lire_entete(octets, TYPE_POSES)?;
        if nombre == 0 || nombre > POSES_PAR_TICK {
            return Err(ErreurTrame::Nombre("poses"));
        }
        let sans = NomCourt {
            place: 0,
            generation: 0,
        };
        let vide = (sans, 0_u8, PositionQ::Absolue([0; 3]), [0.0_f32, 0.0, 0.0, 1.0]);
        let mut poses = [vide; POSES_PAR_TICK];
        for pose in poses.iter_mut().take(nombre) {
            let nom = NomCourt {
                place: lecteur.u16()?,
                generation: lecteur.u8()?,
            };
            let octet = lecteur.u8()?;
            let numero = octet & !POSE_ABSOLUE;
            if usize::from(numero) > MORCEAUX_MAX {
                return Err(ErreurTrame::Valeur("numéro de pièce"));
            }
            let (position, rotation) = lecteur.pose(octet & POSE_ABSOLUE == 0)?;
            *pose = (nom, numero, position, rotation);
        }
        lecteur.fin()?;
        let mut recu = Recu::default();
        for &(nom, numero, position, rotation) in &poses[..nombre] {
            if self.appliquer_pose(nom, numero, position, rotation, tick) {
                recu.appliques += 1;
                plus(&mut self.compteurs.poses_appliquees);
            } else {
                recu.ignores += 1;
                plus(&mut self.compteurs.poses_ignorees);
            }
        }
        Ok(recu)
    }

    /// Applique la pose d'une pièce libre. `false` : place inconnue, nom court (place et génération) qui n'est
    /// pas celui de la ligne, ligne sans détail, pièce qui n'est pas libre, pose plus ancienne que le dernier
    /// état de la ligne ou que la dernière pose de la pièce. Le nom court vaut pour une seule vie de l'objet
    /// (identifiant et génération). Une place reprise par un autre objet porte une autre génération : sa pose,
    /// arrivée avant son état, ne bouge pas la pièce de l'ancien objet.
    fn appliquer_pose(
        &mut self,
        nom: NomCourt,
        numero: u8,
        position: PositionQ,
        rotation: [f32; 4],
        tick: u32,
    ) -> bool {
        let Some(ligne) = self.noms.get(&nom.place).and_then(|id| self.lignes.get_mut(id)) else {
            return false;
        };
        if ligne.nom != Some(nom)
            || ligne.revision.is_none()
            || ligne.morceaux.get(&numero) != Some(&EtatMorceau::Libre)
            || tick_plus_recent(ligne.tick_etat, tick)
        {
            return false;
        }
        let connue = ligne.poses.get(&numero).and_then(|p| p.tick);
        if connue.is_some_and(|t| !tick_plus_recent(tick, t)) {
            return false;
        }
        let pose = PoseMorceau {
            position: position_monde(position, ligne.origine),
            rotation,
        };
        ligne.poses.insert(
            numero,
            PoseLibre {
                pose,
                tick: Some(tick),
            },
        );
        true
    }

    fn recevoir_effets(&mut self, octets: &[u8]) -> Result<Recu, ErreurTrame> {
        let (tick, nombre, mut lecteur) = lire_entete(octets, TYPE_EFFETS)?;
        if nombre == 0 || nombre > EFFETS_PAR_TICK {
            return Err(ErreurTrame::Nombre("effets"));
        }
        if octets.len() != ENTETE + nombre * TAILLE_EFFET {
            return Err(ErreurTrame::Taille(octets.len()));
        }
        let vide = EffetChoc {
            id: Id(0),
            generation: 0,
            tick,
            position: [0.0; 3],
            impulsion_ns: 0.0,
        };
        let mut effets = [vide; EFFETS_PAR_TICK];
        for effet in effets.iter_mut().take(nombre) {
            effet.id = Id(lecteur.u64()?);
            effet.generation = lecteur.u16()?;
            effet.position = lecteur.position()?;
            effet.impulsion_ns = f32::from_le_bytes(lecteur.prendre()?);
            if !effet.impulsion_ns.is_finite() || effet.impulsion_ns < 0.0 {
                return Err(ErreurTrame::Valeur("impulsion du choc"));
            }
        }
        lecteur.fin()?;
        let mut recu = Recu::default();
        for effet in &effets[..nombre] {
            if self.garder_effet(effet) {
                recu.appliques += 1;
                plus(&mut self.compteurs.effets_recus);
            } else {
                recu.ignores += 1;
                plus(&mut self.compteurs.effets_ignores);
            }
        }
        Ok(recu)
    }

    /// Garde un effet pour le rendu. `false` : doublon, effet d'une vie passée de l'objet, ou attente pleine.
    fn garder_effet(&mut self, effet: &EffetChoc) -> bool {
        if self.effets_vus.get(&effet.id) == Some(&effet.generation) {
            return false;
        }
        let connue = self
            .lignes
            .get(&effet.id)
            .map(|l| l.generation)
            .or_else(|| self.intacts.get(&effet.id).map(|(g, _)| *g));
        if connue.is_some_and(|g| generation_plus_recente(g, effet.generation)) {
            return false;
        }
        if self.effets.len() >= EFFETS_EN_ATTENTE_MAX {
            return false;
        }
        if self.effets_vus.len() >= EFFETS_VUS_MAX && !self.effets_vus.contains_key(&effet.id) {
            self.effets_vus.pop_first();
        }
        self.effets_vus.insert(effet.id, effet.generation);
        self.effets.push(*effet);
        true
    }
}

// ---------------------------------------------------------------------------------------------------------
// Serveur
// ---------------------------------------------------------------------------------------------------------

/// Identifiant d'un client. Opaque pour le moteur : le jeu le lie à une connexion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IdClient(pub u64);

/// Trames d'un client pour un tick. Une trame vide n'est pas à envoyer. Les tampons se réutilisent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Trames {
    /// États, résumés, zone : canal fiable et ordonné.
    pub fiable: Vec<u8>,
    /// Poses des pièces éveillées : canal non fiable, séquencé.
    pub poses: Vec<u8>,
    /// Chocs des ruptures du tick : canal non fiable.
    pub effets: Vec<u8>,
}

impl Trames {
    /// Aucune trame à envoyer.
    pub fn is_empty(&self) -> bool {
        self.fiable.is_empty() && self.poses.is_empty() && self.effets.is_empty()
    }

    /// Nombre total d'octets des trois trames.
    pub fn octets(&self) -> usize {
        self.fiable.len() + self.poses.len() + self.effets.len()
    }
}

/// Compteurs du serveur, depuis sa création. Ils saturent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompteursDiffusion {
    /// Files de client pleines : la zone du client a été parcourue de nouveau.
    pub debordements: u64,
    /// Effets non envoyés (plus de [`EFFETS_PAR_TICK`] pour un client pendant un tick).
    pub effets_perdus: u64,
    /// Poses non lues (plus de [`POSES_DU_PAS_MAX`] pendant un pas).
    pub poses_perdues: u64,
    /// Valeurs non descriptibles sur le réseau (position hors bornes, ligne sans pièce).
    pub anomalies: u64,
    /// Demandes d'état acceptées.
    pub demandes_acceptees: u64,
    /// Messages de client refusés.
    pub messages_refuses: u64,
}

/// Ce que le serveur garde d'un objet cassé pour la diffusion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Repere {
    cellule: Cellule,
    generation: u16,
    retire: bool,
    /// Nom court de cette vie de l'objet (identifiant et génération) dans la trame des poses. `None` : plus de
    /// nom libre (anomalie : la table a moins de lignes que de noms).
    nom: Option<NomCourt>,
}

/// Noms courts des objets cassés : places 0 à 65 534. Une place rendue est reprise le plus tard possible (file),
/// et avec une autre génération : un client en retard ne lit pas la pose d'un autre objet.
#[derive(Debug, Clone, Default)]
struct NomsCourts {
    /// Première place jamais donnée.
    suivant: u16,
    /// Places rendues, de la plus ancienne à la plus récente. Au plus 65 535.
    rendus: VecDeque<u16>,
    /// Génération de chaque place déjà reprise, à l'indice de la place : nombre de reprises, modulo 256. Une
    /// place sans entrée a la génération 0. Au plus 65 535 octets.
    generations: Vec<u8>,
}

impl NomsCourts {
    fn prendre(&mut self) -> Option<NomCourt> {
        if self.suivant < SANS_NOM {
            self.suivant += 1;
            return Some(NomCourt {
                place: self.suivant - 1,
                generation: 0,
            });
        }
        let place = self.rendus.pop_front()?;
        // Reprise : la génération de la place avance. Borne : la place tient sur 16 bits.
        let indice = usize::from(place);
        if self.generations.len() <= indice {
            self.generations.resize(indice + 1, 0);
        }
        let generation = self.generations[indice].wrapping_add(1);
        self.generations[indice] = generation;
        Some(NomCourt { place, generation })
    }

    fn rendre(&mut self, nom: Option<NomCourt>) {
        if let Some(nom) = nom {
            self.rendus.push_back(nom.place);
        }
    }
}

/// Parcours des lignes d'une cellule pour un client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Parcours {
    /// Dernier objet envoyé. `None` : début de la cellule.
    curseur: Option<Id>,
    /// Cellule de la zone proche : états complets. Sinon : résumés.
    detail: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Balayage {
    #[default]
    Non,
    DebutAEnvoyer,
    EnCours,
}

/// État de la diffusion pour un client.
#[derive(Debug, Clone, Default)]
struct Abonne {
    /// Cellule du client. `None` : le jeu n'a pas encore donné sa position, rien n'est envoyé.
    cellule: Option<Cellule>,
    /// Cellule de la dernière opération `Zone` envoyée.
    zone_annoncee: Option<Cellule>,
    /// Objets dont l'état est à envoyer, avec leur cellule.
    file: BTreeMap<Id, Cellule>,
    /// Cellules dont les lignes sont à envoyer.
    parcours: BTreeMap<Cellule, Parcours>,
    balayage: Balayage,
    derniere_demande: Option<u64>,
    /// Tick du dernier message lu.
    tick_message: Option<u64>,
    /// Dernière pose envoyée, pour le tour de rôle.
    curseur_poses: Option<(Id, u8)>,
    refus: u32,
}

/// Diffusion de l'état de la destruction aux clients, tenue par le serveur.
#[derive(Debug, Clone)]
pub struct Diffusion {
    /// Rayon de la zone du résumé, en cellules.
    rayon: u8,
    clients: BTreeMap<IdClient, Abonne>,
    /// Objets cassés connus de la diffusion.
    objets: BTreeMap<Id, Repere>,
    noms: NomsCourts,
    /// Objets cassés de chaque cellule.
    cellules: BTreeMap<Cellule, BTreeSet<Id>>,
    /// Tick du dernier pas.
    tick: u64,
    /// Changements du pas : cellule, objet, changement visible de loin.
    changements: Vec<(Cellule, Id, bool)>,
    /// Effets du pas, triés par cellule.
    effets: Vec<(Cellule, EffetChoc)>,
    /// Poses du pas, triées par cellule, objet et pièce.
    poses: Vec<(Cellule, Id, u8, PoseMorceau, NomCourt)>,
    tampon_cellules: Vec<Cellule>,
    tampon_indices: Vec<usize>,
    compteurs: CompteursDiffusion,
}

impl Default for Diffusion {
    fn default() -> Self {
        Self::new()
    }
}

/// Vide la file du client et lance le parcours de toute sa zone, avec un balayage.
fn relancer(abonne: &mut Abonne, cellules: &BTreeMap<Cellule, BTreeSet<Id>>, rayon: u8) {
    abonne.file.clear();
    abonne.parcours.clear();
    abonne.balayage = Balayage::DebutAEnvoyer;
    let Some(centre) = abonne.cellule else {
        return;
    };
    for cellule in cellules_zone(centre, rayon) {
        if cellules.contains_key(&cellule) {
            abonne.parcours.insert(
                cellule,
                Parcours {
                    curseur: None,
                    detail: cellule.distance(centre) <= i32::from(RAYON_PROCHE),
                },
            );
        }
    }
}

impl Diffusion {
    /// Diffusion sans client, zone du résumé de [`RAYON_RESUME`] cellules.
    pub fn new() -> Self {
        Self::avec_rayon_resume(RAYON_RESUME)
    }

    /// Diffusion sans client, zone du résumé de `rayon_cellules` cellules. Le rayon est ramené entre
    /// [`RAYON_PROCHE`] et [`RAYON_RESUME_MAX`].
    pub fn avec_rayon_resume(rayon_cellules: u8) -> Self {
        Self {
            rayon: rayon_cellules.clamp(RAYON_PROCHE, RAYON_RESUME_MAX),
            clients: BTreeMap::new(),
            objets: BTreeMap::new(),
            noms: NomsCourts::default(),
            cellules: BTreeMap::new(),
            tick: 0,
            changements: Vec::new(),
            effets: Vec::new(),
            poses: Vec::new(),
            tampon_cellules: Vec::new(),
            tampon_indices: Vec::new(),
            compteurs: CompteursDiffusion::default(),
        }
    }

    /// Rayon de la zone du résumé, en cellules.
    pub const fn rayon_resume(&self) -> u8 {
        self.rayon
    }

    /// Nombre de clients.
    pub fn nombre_clients(&self) -> usize {
        self.clients.len()
    }

    /// Compteurs depuis la création.
    pub const fn compteurs(&self) -> CompteursDiffusion {
        self.compteurs
    }

    /// Nombre de messages refusés du client (trame non valide, message en trop, demande trop tôt). Le jeu
    /// décide la sanction. `None` : client inconnu.
    pub fn refus(&self, client: IdClient) -> Option<u32> {
        self.clients.get(&client).map(|a| a.refus)
    }

    /// Nombre d'identifiants dans la file du client. `None` : client inconnu.
    pub fn file(&self, client: IdClient) -> Option<usize> {
        self.clients.get(&client).map(|a| a.file.len())
    }

    /// Ajoute un client. Il reçoit l'état de sa zone après [`Diffusion::placer_client`], sans le demander.
    pub fn ajouter_client(&mut self, client: IdClient) -> Result<(), ErreurReseau> {
        if self.clients.contains_key(&client) {
            return Err(ErreurReseau::ClientPresent);
        }
        if self.clients.len() >= CLIENTS_MAX {
            return Err(ErreurReseau::TropDeClients);
        }
        self.clients.insert(client, Abonne::default());
        Ok(())
    }

    /// Retire un client (déconnexion). Rend `false` si le client n'est pas connu.
    pub fn retirer_client(&mut self, client: IdClient) -> bool {
        self.clients.remove(&client).is_some()
    }

    /// Donne la position du client (m, repère du monde) : le centre de sa zone d'intérêt. La position vient du
    /// serveur, jamais d'un message du client.
    pub fn placer_client(&mut self, client: IdClient, position: [f64; 3]) -> Result<(), ErreurReseau> {
        let apres = Cellule::de(position[0], position[2]).ok_or(ErreurReseau::Position)?;
        let rayon = i32::from(self.rayon);
        let proche = i32::from(RAYON_PROCHE);
        let abonne = self.clients.get_mut(&client).ok_or(ErreurReseau::ClientInconnu)?;
        let avant = abonne.cellule;
        if avant == Some(apres) {
            return Ok(());
        }
        abonne.cellule = Some(apres);
        // Parcours en cours : les cellules sorties partent ; une cellule qui devient proche repart du début,
        // avec les états complets.
        abonne
            .parcours
            .retain(|cellule, _| cellule.distance(apres) <= rayon);
        for (cellule, parcours) in &mut abonne.parcours {
            let detail = cellule.distance(apres) <= proche;
            if detail && !parcours.detail {
                parcours.curseur = None;
            }
            parcours.detail = detail;
        }
        for cellule in cellules_zone(apres, self.rayon) {
            if !self.cellules.contains_key(&cellule) {
                continue;
            }
            let distance = cellule.distance(apres);
            let distance_avant = avant.map(|a| cellule.distance(a));
            let entrante = distance_avant.is_none_or(|d| d > rayon);
            let devient_proche = distance <= proche && distance_avant.is_some_and(|d| d > proche);
            if entrante || devient_proche {
                abonne.parcours.insert(
                    cellule,
                    Parcours {
                        curseur: None,
                        detail: distance <= proche,
                    },
                );
            }
        }
        Ok(())
    }

    /// Lit un message du client. Le seul message valide est [`DEMANDE`]. La table n'est pas un paramètre : un
    /// client ne change jamais l'état du monde.
    ///
    /// Bornes : un message par client et par tick ; une demande acceptée par [`DELAI_DEMANDE_TICKS`]. Une
    /// demande acceptée relance le parcours de la zone du client, au débit normal des trames. Tout refus est
    /// compté ([`Diffusion::refus`]).
    pub fn recevoir(&mut self, client: IdClient, octets: &[u8], tick: u64) -> Result<(), ErreurReseau> {
        let abonne = self.clients.get_mut(&client).ok_or(ErreurReseau::ClientInconnu)?;
        let resultat = if abonne.tick_message == Some(tick) {
            // Le message n'est pas lu.
            Err(ErreurReseau::TropDeMessages)
        } else {
            abonne.tick_message = Some(tick);
            match *octets {
                [TYPE_DEMANDE, VERSION_PROTOCOLE] => match abonne.derniere_demande {
                    // Un tick qui recule est traité comme une demande trop tôt.
                    Some(d) if tick.saturating_sub(d) < DELAI_DEMANDE_TICKS => {
                        Err(ErreurReseau::DemandeTropTot {
                            reste: DELAI_DEMANDE_TICKS - tick.saturating_sub(d),
                        })
                    }
                    _ => Ok(()),
                },
                [TYPE_DEMANDE, version] => Err(ErreurTrame::VersionProtocole(version).into()),
                [genre, _] => Err(ErreurTrame::Type(genre).into()),
                _ => Err(ErreurTrame::Taille(octets.len()).into()),
            }
        };
        match resultat {
            Ok(()) => {
                abonne.derniere_demande = Some(tick);
                relancer(abonne, &self.cellules, self.rayon);
                plus(&mut self.compteurs.demandes_acceptees);
            }
            Err(_) => {
                abonne.refus = abonne.refus.saturating_add(1);
                plus(&mut self.compteurs.messages_refuses);
            }
        }
        resultat
    }

    /// Reconstruit la diffusion depuis la table (table rechargée) : tous les clients reçoivent de nouveau
    /// l'état de leur zone, avec un balayage.
    pub fn reprendre(&mut self, table: &TableEtats) {
        for repere in self.objets.values() {
            self.noms.rendre(repere.nom);
        }
        self.objets.clear();
        self.cellules.clear();
        for (id, ligne) in table.lignes() {
            self.indexer(id, Some(ligne));
        }
        for abonne in self.clients.values_mut() {
            relancer(abonne, &self.cellules, self.rayon);
        }
    }

    /// Met à jour le repère de l'objet `id`. Rend la cellule du changement, et `true` si le changement se
    /// voit de loin (naissance, remise, autre génération, toutes les pièces retirées). `None` : rien à dire.
    fn indexer(&mut self, id: Id, ligne: Option<&Ligne>) -> Option<(Cellule, bool)> {
        let avant = self.objets.get(&id).copied();
        let Some(ligne) = ligne else {
            // Ligne supprimée : l'objet est revenu à l'état de la carte.
            let avant = avant?;
            self.noms.rendre(avant.nom);
            self.objets.remove(&id);
            self.sortir_de_cellule(id, avant.cellule);
            return Some((avant.cellule, true));
        };
        let Some(cellule) = Cellule::de(ligne.boite_intacte.centre[0], ligne.boite_intacte.centre[2]) else {
            plus(&mut self.compteurs.anomalies);
            return None;
        };
        // Le nom court vaut pour une vie de l'objet : une autre génération prend un autre nom.
        let nom = match avant {
            Some(avant) if avant.generation == ligne.generation => avant.nom,
            _ => {
                self.noms.rendre(avant.and_then(|a| a.nom));
                let nom = self.noms.prendre();
                if nom.is_none() {
                    plus(&mut self.compteurs.anomalies);
                }
                nom
            }
        };
        let apres = Repere {
            cellule,
            generation: ligne.generation,
            retire: tout_retire(ligne),
            nom,
        };
        if let Some(avant) = avant.filter(|a| a.cellule != cellule) {
            self.sortir_de_cellule(id, avant.cellule);
        }
        self.objets.insert(id, apres);
        self.cellules.entry(cellule).or_default().insert(id);
        Some((cellule, avant != Some(apres)))
    }

    fn sortir_de_cellule(&mut self, id: Id, cellule: Cellule) {
        if let Some(objets) = self.cellules.get_mut(&cellule) {
            objets.remove(&id);
            if objets.is_empty() {
                self.cellules.remove(&cellule);
            }
        }
    }

    /// Prend les changements d'un pas fixe. À appeler une fois par pas, après [`TableEtats::publier`], avec la
    /// publication de ce pas et les poses des corps éveillés ([`crate::Corps::poses_eveillees`]).
    pub fn apres_pas<P>(&mut self, tick: u64, publication: &Publication, table: &TableEtats, poses: P)
    where
        P: IntoIterator<Item = (Id, u8, PoseMorceau)>,
    {
        self.tick = tick;
        // 1. Objets modifiés : repères, puis files des clients.
        let mut changements = mem::take(&mut self.changements);
        changements.clear();
        for &id in &publication.modifies {
            if let Some((cellule, lointain)) = self.indexer(id, table.ligne(id)) {
                changements.push((cellule, id, lointain));
            }
        }
        if !changements.is_empty() {
            let rayon = i32::from(self.rayon);
            for abonne in self.clients.values_mut() {
                let Some(centre) = abonne.cellule else {
                    continue;
                };
                for &(cellule, id, lointain) in &changements {
                    let distance = cellule.distance(centre);
                    if distance > rayon || (distance > i32::from(RAYON_PROCHE) && !lointain) {
                        continue;
                    }
                    if abonne.file.len() >= FILE_MAX && !abonne.file.contains_key(&id) {
                        // File pleine : les repères sont à jour, le parcours de la zone dira tout.
                        relancer(abonne, &self.cellules, self.rayon);
                        plus(&mut self.compteurs.debordements);
                        break;
                    }
                    abonne.file.insert(id, cellule);
                }
            }
        }
        self.changements = changements;
        // 2. Effets des ruptures du pas.
        self.effets.clear();
        for evenement in &publication.evenements {
            let Evenement::ObjetCasse {
                id,
                impulsion_ns,
                position,
                ..
            } = evenement
            else {
                continue;
            };
            // Objet cassé et remis pendant le même pas : pas d'effet.
            let (Some(repere), Some(ligne)) = (self.objets.get(id), table.ligne(*id)) else {
                continue;
            };
            if quantifier_position(*position).is_none() || !impulsion_ns.is_finite() || *impulsion_ns < 0.0 {
                plus(&mut self.compteurs.anomalies);
                continue;
            }
            self.effets.push((
                repere.cellule,
                EffetChoc {
                    id: *id,
                    generation: ligne.generation,
                    tick: tick as u32,
                    position: *position,
                    impulsion_ns: *impulsion_ns,
                },
            ));
        }
        self.effets.sort_by_key(|(cellule, effet)| (*cellule, effet.id));
        // 3. Poses des pièces éveillées, rangées par la cellule de leur objet.
        self.poses.clear();
        for (id, numero, pose) in poses {
            let Some(repere) = self.objets.get(&id) else {
                continue;
            };
            if self.poses.len() >= POSES_DU_PAS_MAX {
                plus(&mut self.compteurs.poses_perdues);
                continue;
            }
            // Sans nom court, le client ne peut pas lire la pose : elle n'est pas envoyée.
            let Some(nom) = repere.nom else {
                continue;
            };
            self.poses.push((repere.cellule, id, numero, pose, nom));
        }
        self.poses
            .sort_by_key(|&(cellule, id, numero, _, _)| (cellule, id, numero));
    }

    /// Écrit les trames du client pour le dernier pas ([`Diffusion::apres_pas`]). Une trame vide n'est pas à
    /// envoyer. À appeler une fois par client et par pas : les effets d'un pas ne sont pas gardés.
    pub fn trames(
        &mut self,
        client: IdClient,
        table: &TableEtats,
        sortie: &mut Trames,
    ) -> Result<(), ErreurReseau> {
        sortie.fiable.clear();
        sortie.poses.clear();
        sortie.effets.clear();
        let Self {
            rayon,
            clients,
            objets: reperes,
            cellules,
            tick,
            effets,
            poses,
            tampon_cellules,
            tampon_indices,
            compteurs,
            ..
        } = self;
        let abonne = clients.get_mut(&client).ok_or(ErreurReseau::ClientInconnu)?;
        let Some(centre) = abonne.cellule else {
            return Ok(());
        };
        let proche = i32::from(RAYON_PROCHE);
        let lointain = i32::from(*rayon);

        // --- Trame fiable ---
        let f = &mut sortie.fiable;
        ecrire_entete(f, TYPE_FIABLE, *tick);
        let mut operations = 0_usize;
        let mut etats = 0_usize;
        let mut resumes = 0_usize;
        if abonne.zone_annoncee != Some(centre) {
            f.push(OP_ZONE);
            ecrire_cellule(f, centre);
            f.push(*rayon);
            operations += 1;
            abonne.zone_annoncee = Some(centre);
        }
        if abonne.balayage == Balayage::DebutAEnvoyer {
            f.push(OP_DEBUT_BALAYAGE);
            operations += 1;
            abonne.balayage = Balayage::EnCours;
        }
        // File : les changements récents d'abord, par `Id`.
        let mut plein = false;
        while let Some((&id, &cellule)) = abonne.file.first_key_value() {
            let distance = cellule.distance(centre);
            if distance > lointain {
                abonne.file.pop_first();
                continue;
            }
            if operations >= OPERATIONS_PAR_TRAME {
                plein = true;
                break;
            }
            let debut = f.len();
            match table.ligne(id) {
                Some(ligne) if distance > proche => {
                    if resumes >= RESUMES_PAR_TICK {
                        plein = true;
                        break;
                    }
                    f.push(OP_RESUMES);
                    ecrire_cellule(f, cellule);
                    f.push(1);
                    ecrire_resume(f, id, ligne);
                    resumes += 1;
                }
                _ => {
                    if etats >= ETATS_PAR_TICK {
                        plein = true;
                        break;
                    }
                    if !ecrire_etat(f, id, cellule, reperes.get(&id).and_then(|r| r.nom), table) {
                        f.truncate(debut);
                        plus(&mut compteurs.anomalies);
                        abonne.file.pop_first();
                        continue;
                    }
                    etats += 1;
                }
            }
            if f.len() > TRAME_MAX {
                f.truncate(debut);
                plein = true;
                break;
            }
            operations += 1;
            abonne.file.pop_first();
        }
        // Parcours des cellules : les plus proches d'abord.
        if !plein && !abonne.parcours.is_empty() {
            tampon_cellules.clear();
            tampon_cellules.extend(abonne.parcours.keys().copied());
            tampon_cellules.sort_by_key(|c| (c.distance(centre), *c));
            // Un budget atteint (états ou résumés) arrête les cellules de ce genre seulement.
            let (mut etats_pleins, mut resumes_pleins) = (false, false);
            for &cellule in tampon_cellules.iter() {
                let Some(parcours) = abonne.parcours.get_mut(&cellule) else {
                    continue;
                };
                if (parcours.detail && etats_pleins) || (!parcours.detail && resumes_pleins) {
                    continue;
                }
                let mut fini = true;
                let mut trame_pleine = false;
                if let Some(objets) = cellules.get(&cellule) {
                    let borne = parcours.curseur.map_or(Unbounded, Excluded);
                    let mut reste = objets.range((borne, Unbounded)).peekable();
                    if parcours.detail {
                        for &id in reste {
                            if operations >= OPERATIONS_PAR_TRAME {
                                trame_pleine = true;
                                break;
                            }
                            if etats >= ETATS_PAR_TICK {
                                fini = false;
                                etats_pleins = true;
                                break;
                            }
                            let debut = f.len();
                            if ecrire_etat(f, id, cellule, reperes.get(&id).and_then(|r| r.nom), table) {
                                if f.len() > TRAME_MAX {
                                    f.truncate(debut);
                                    trame_pleine = true;
                                    break;
                                }
                                etats += 1;
                                operations += 1;
                            } else {
                                f.truncate(debut);
                                plus(&mut compteurs.anomalies);
                            }
                            parcours.curseur = Some(id);
                        }
                    } else if reste.peek().is_some() {
                        if operations >= OPERATIONS_PAR_TRAME
                            || f.len() + ENTETE_RESUMES + TAILLE_RESUME > TRAME_MAX
                        {
                            trame_pleine = true;
                        } else if resumes >= RESUMES_PAR_TICK {
                            fini = false;
                            resumes_pleins = true;
                        } else {
                            let debut = f.len();
                            f.push(OP_RESUMES);
                            ecrire_cellule(f, cellule);
                            f.push(0);
                            let mut groupe = 0_u8;
                            for &id in reste {
                                if resumes >= RESUMES_PAR_TICK {
                                    fini = false;
                                    resumes_pleins = true;
                                    break;
                                }
                                if f.len() + TAILLE_RESUME > TRAME_MAX {
                                    trame_pleine = true;
                                    break;
                                }
                                if let Some(ligne) = table.ligne(id) {
                                    ecrire_resume(f, id, ligne);
                                    groupe += 1;
                                    resumes += 1;
                                }
                                parcours.curseur = Some(id);
                            }
                            if groupe == 0 {
                                f.truncate(debut);
                            } else {
                                f[debut + ENTETE_RESUMES - 1] = groupe;
                                operations += 1;
                            }
                        }
                    }
                }
                if trame_pleine {
                    break;
                }
                if fini {
                    abonne.parcours.remove(&cellule);
                }
            }
        }
        if abonne.balayage == Balayage::EnCours
            && abonne.parcours.is_empty()
            && operations < OPERATIONS_PAR_TRAME
            && f.len() < TRAME_MAX
        {
            f.push(OP_FIN_BALAYAGE);
            operations += 1;
            abonne.balayage = Balayage::Non;
        }
        if operations == 0 {
            f.clear();
        } else {
            f[PLACE_NOMBRE] = operations as u8;
        }

        // --- Trame des poses : pièces éveillées des objets de la zone proche ---
        tampon_indices.clear();
        for cellule in cellules_zone(centre, RAYON_PROCHE) {
            let debut = poses.partition_point(|p| p.0 < cellule);
            tampon_indices.extend((debut..poses.len()).take_while(|&i| poses[i].0 == cellule));
        }
        let nombre = tampon_indices.len();
        if nombre > 0 {
            // Trop de pièces pour une trame : envoi à tour de rôle, dans l'ordre (objet, pièce).
            let depart = if nombre > POSES_PAR_TICK {
                tampon_indices.sort_by_key(|&i| (poses[i].1, poses[i].2));
                abonne.curseur_poses.map_or(0, |curseur| {
                    tampon_indices.partition_point(|&i| (poses[i].1, poses[i].2) <= curseur) % nombre
                })
            } else {
                0
            };
            let f = &mut sortie.poses;
            ecrire_entete(f, TYPE_POSES, *tick);
            let mut ecrites = 0_u8;
            for k in 0..nombre.min(POSES_PAR_TICK) {
                let (cellule, id, numero, pose, nom) = &poses[tampon_indices[(depart + k) % nombre]];
                abonne.curseur_poses = Some((*id, *numero));
                let Some(objet) = table.ligne(*id) else {
                    continue;
                };
                // La même origine que dans l'état de l'objet : le client la connaît.
                let (x, z, y) = origine_de(objet, *cellule);
                let Some(pose) = quantifier_pose(pose, origine_mm(*cellule, x, z, y)) else {
                    plus(&mut compteurs.anomalies);
                    continue;
                };
                f.extend_from_slice(&nom.place.to_le_bytes());
                f.push(nom.generation);
                f.push(match pose.position {
                    PositionQ::Relative(_) => *numero,
                    PositionQ::Absolue(_) => *numero | POSE_ABSOLUE,
                });
                ecrire_pose(f, &pose);
                ecrites += 1;
            }
            if ecrites == 0 {
                f.clear();
            } else {
                f[PLACE_NOMBRE] = ecrites;
            }
        }

        // --- Trame des effets : ruptures du pas dans la zone proche ---
        tampon_indices.clear();
        for cellule in cellules_zone(centre, RAYON_PROCHE) {
            let debut = effets.partition_point(|e| e.0 < cellule);
            tampon_indices.extend((debut..effets.len()).take_while(|&i| effets[i].0 == cellule));
        }
        if !tampon_indices.is_empty() {
            let f = &mut sortie.effets;
            ecrire_entete(f, TYPE_EFFETS, *tick);
            let mut ecrits = 0_u8;
            for &i in tampon_indices.iter() {
                if usize::from(ecrits) >= EFFETS_PAR_TICK {
                    plus(&mut compteurs.effets_perdus);
                    continue;
                }
                let effet = &effets[i].1;
                // La position est quantifiable : vérifié dans `apres_pas`.
                let Some(position) = quantifier_position(effet.position) else {
                    continue;
                };
                f.extend_from_slice(&effet.id.0.to_le_bytes());
                f.extend_from_slice(&effet.generation.to_le_bytes());
                ecrire_position(f, position);
                f.extend_from_slice(&effet.impulsion_ns.to_le_bytes());
                ecrits += 1;
            }
            if ecrits == 0 {
                f.clear();
            } else {
                f[PLACE_NOMBRE] = ecrits;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use mcf_monde::Obb;

    use super::*;
    use crate::{
        definition::Definition,
        etat::{Cause, Rupture},
        fiche::Fiche,
        fixture::{FICHE_LAMPADAIRE, lampadaire},
    };

    /// Numéro de la pièce du lampadaire d'essai (`MORCEAU_1`).
    const MAT: u8 = 1;
    /// Taille d'une pose en position relative, dans la trame des poses.
    const POSE_RELATIVE: usize = 16;
    /// Écart toléré d'une position lue (m) : un demi-millimètre, et l'arrondi.
    const ECART_POSITION_M: f64 = 0.000_501;
    /// Écart toléré d'une rotation lue (rad).
    const ECART_ROTATION_RAD: f64 = 3.0e-4;

    /// Suite pseudo-aléatoire à graine fixe (xorshift64*).
    struct Alea(u64);

    impl Alea {
        fn suivant(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn sous(&mut self, n: usize) -> usize {
            (self.suivant() % n as u64) as usize
        }

        fn unite(&mut self) -> f64 {
            (self.suivant() >> 11) as f64 / (1_u64 << 53) as f64
        }
    }

    fn boite(x: f64, z: f64) -> Obb {
        Obb {
            centre: [x, 4.0, z],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            demi: [0.2, 4.0, 0.2],
        }
    }

    /// Pose en (`x`, `y`, `z`), tournée de `angle` autour de Z.
    fn pose(x: f64, y: f64, z: f64, angle: f32) -> PoseMorceau {
        let (sinus, cosinus) = bevy::math::ops::sin_cos(angle * 0.5);
        PoseMorceau {
            position: [x, y, z],
            rotation: [0.0, 0.0, sinus, cosinus],
        }
    }

    fn ecart_position(a: &PoseMorceau, b: &PoseMorceau) -> f64 {
        (0..3)
            .map(|i| (a.position[i] - b.position[i]).abs())
            .fold(0.0, f64::max)
    }

    /// Angle entre deux rotations (rad).
    fn ecart_rotation(a: &PoseMorceau, b: &PoseMorceau) -> f64 {
        let (a, b) = (a.rotation.map(f64::from), b.rotation.map(f64::from));
        let norme = |q: &[f64; 4]| q.iter().map(|x| x * x).sum::<f64>().sqrt();
        let produit: f64 = (0..4).map(|i| a[i] * b[i]).sum::<f64>() / (norme(&a) * norme(&b));
        2.0 * produit.abs().min(1.0).acos()
    }

    fn poses_proches(a: &PoseMorceau, b: &PoseMorceau) -> bool {
        ecart_position(a, b) <= ECART_POSITION_M && ecart_rotation(a, b) <= ECART_ROTATION_RAD
    }

    /// Serveur d'essai : table, diffusion, et compte des octets par client.
    struct Banc {
        definition: Definition,
        table: TableEtats,
        diffusion: Diffusion,
        tick: u64,
        trames: Trames,
        /// Octets envoyés à chaque client : fiable, poses, effets.
        octets: BTreeMap<u64, [usize; 3]>,
        /// Toutes les trames envoyées.
        journal: Vec<Vec<u8>>,
    }

    impl Banc {
        fn new() -> Self {
            Self::avec(Diffusion::new())
        }

        fn avec(diffusion: Diffusion) -> Self {
            let fiche = Fiche::lire(FICHE_LAMPADAIRE.as_bytes()).unwrap();
            Self {
                definition: Definition::lire("essai.glb", fiche, &lampadaire().glb()).unwrap(),
                table: TableEtats::new(),
                diffusion,
                tick: 0,
                trames: Trames::default(),
                octets: BTreeMap::new(),
                journal: Vec::new(),
            }
        }

        fn client(&mut self, client: u64, x: f64, z: f64) {
            self.diffusion.ajouter_client(IdClient(client)).unwrap();
            self.placer(client, x, z);
        }

        fn placer(&mut self, client: u64, x: f64, z: f64) {
            self.diffusion
                .placer_client(IdClient(client), [x, 0.0, z])
                .unwrap();
        }

        /// Casse le lampadaire `id`, posé en (`x`, `z`).
        fn casser(&mut self, id: u64, x: f64, z: f64) {
            let rupture = Rupture {
                tick: self.tick + 1,
                impulsion_ns: 8_000.0,
                cause: Some(Cause(7)),
                position: [x, 0.5, z],
                boite_avant: boite(x, z),
                boite_apres: None,
            };
            self.table.casser(Id(id), &self.definition, &rupture).unwrap();
        }

        /// Change l'état du mât du lampadaire `id`.
        fn changer(&mut self, id: u64, etat: EtatMorceau) {
            let generation = self.table.ligne(Id(id)).unwrap().generation;
            self.table.changer_morceau(Id(id), generation, MAT, etat).unwrap();
        }

        fn remettre(&mut self, id: u64) {
            self.table.remettre(Id(id), self.tick + 1, |_, _| true).unwrap();
        }

        /// Un pas du serveur : publication de la table, puis diffusion.
        fn avancer(&mut self, poses: &[(Id, u8, PoseMorceau)]) {
            self.tick += 1;
            let publication = self.table.publier();
            self.diffusion
                .apres_pas(self.tick, &publication, &self.table, poses.iter().copied());
        }

        /// Trames du client pour le pas en cours. Les bornes de taille sont vérifiées ici.
        fn trames_de(&mut self, client: u64) -> Trames {
            self.diffusion
                .trames(IdClient(client), &self.table, &mut self.trames)
                .unwrap();
            let compte = self.octets.entry(client).or_default();
            let trames = [&self.trames.fiable, &self.trames.poses, &self.trames.effets];
            for (i, trame) in trames.into_iter().enumerate() {
                assert!(trame.len() <= TRAME_MAX, "trame de {} octets", trame.len());
                compte[i] += trame.len();
                if !trame.is_empty() {
                    self.journal.push(trame.clone());
                }
            }
            self.trames.clone()
        }

        /// Un pas du serveur, puis chaque client lit ses trames : fiable, poses, effets.
        fn pas(
            &mut self,
            poses: &[(Id, u8, PoseMorceau)],
            clients: &mut [(u64, &mut Recepteur)],
        ) -> Vec<[Recu; 3]> {
            self.avancer(poses);
            let mut recus = Vec::new();
            for (client, recepteur) in clients.iter_mut() {
                let trames = self.trames_de(*client);
                let mut recu = [Recu::default(); 3];
                for (i, trame) in [&trames.fiable, &trames.poses, &trames.effets]
                    .into_iter()
                    .enumerate()
                {
                    if !trame.is_empty() {
                        recu[i] = recepteur.recevoir(trame).unwrap();
                    }
                }
                recus.push(recu);
            }
            recus
        }
    }

    /// Le client en (`x`, `z`) sait exactement ce que la table dit pour sa zone : état complet dans la zone
    /// proche, résumé dans la zone du résumé, rien au-delà.
    fn verifier_accord(recepteur: &Recepteur, table: &TableEtats, x: f64, z: f64, rayon: u8) {
        let centre = Cellule::de(x, z).unwrap();
        let mut attendues = 0;
        for (id, ligne) in table.lignes() {
            let cellule = Cellule::de(ligne.boite_intacte.centre[0], ligne.boite_intacte.centre[2]).unwrap();
            let distance = cellule.distance(centre);
            if distance > i32::from(rayon) {
                assert!(
                    recepteur.ligne(id).is_none(),
                    "objet {id:?} hors de la zone, connu du client"
                );
                continue;
            }
            attendues += 1;
            let connue = recepteur
                .ligne(id)
                .unwrap_or_else(|| panic!("objet {id:?} inconnu du client"));
            assert_eq!(connue.generation, ligne.generation, "objet {id:?}");
            assert_eq!(connue.cellule, cellule);
            assert_eq!(connue.retire, tout_retire(ligne));
            if distance > i32::from(RAYON_PROCHE) {
                assert_eq!(connue.version(), None, "objet {id:?} : résumé attendu");
                assert!(connue.morceaux.is_empty());
                continue;
            }
            assert_eq!(connue.version(), Some(ligne.version()), "objet {id:?}");
            assert_eq!(connue.morceaux.len(), ligne.morceaux.len());
            for (numero, etat) in &ligne.morceaux {
                match (etat, &connue.morceaux[numero]) {
                    (EtatMorceau::Endormi(a), EtatMorceau::Endormi(b)) => {
                        assert!(poses_proches(a, b), "pose finale de {id:?} : {a:?} et {b:?}");
                    }
                    (a, b) => assert_eq!(a, b),
                }
            }
        }
        assert_eq!(
            recepteur.len(),
            attendues,
            "le client connaît un objet que la table n'a pas"
        );
    }

    /// État du client, sans ses compteurs.
    type Photo = (
        Option<(Cellule, u8)>,
        BTreeMap<Id, LigneClient>,
        BTreeMap<Id, (u16, Cellule)>,
        Vec<EffetChoc>,
    );

    fn photo(recepteur: &Recepteur) -> Photo {
        (
            recepteur.zone,
            recepteur.lignes.clone(),
            recepteur.intacts.clone(),
            recepteur.effets.clone(),
        )
    }

    #[test]
    fn quantification_bornee() {
        let mut alea = Alea(0x51CE_2026_1219_0001);
        let (mut pire_position, mut pire_rotation) = (0.0_f64, 0.0_f64);
        let mut essais = vec![
            pose(0.0, 0.0, 0.0, 0.0),
            pose(-16_000.0, 812.345_6, 16_000.0, 3.1),
            PoseMorceau {
                position: [1.0, 2.0, 3.0],
                rotation: [0.5, 0.5, 0.5, 0.5],
            },
            PoseMorceau {
                position: [1.0, 2.0, 3.0],
                rotation: [0.0, -1.0, 0.0, 0.0],
            },
        ];
        for _ in 0..20_000 {
            let mut rotation = [0.0_f32; 4];
            for x in &mut rotation {
                *x = (alea.unite() * 2.0 - 1.0) as f32;
            }
            let norme = rotation.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norme < 0.1 {
                continue;
            }
            essais.push(PoseMorceau {
                position: [
                    (alea.unite() - 0.5) * 32_000.0,
                    (alea.unite() - 0.5) * 4_000.0,
                    (alea.unite() - 0.5) * 32_000.0,
                ],
                rotation: rotation.map(|x| x / norme),
            });
        }
        for essai in &essais {
            // Deux origines : le centre du monde (position absolue, sauf près du centre), puis un point à moins
            // de 1 m de la pose (position relative).
            let proche = essai.position.map(|x| x.floor() as i64 * 1_000);
            for (origine, relative_attendue) in [([0; 3], None), (proche, Some(true))] {
                let quantifiee = quantifier_pose(essai, origine).unwrap();
                let relative = matches!(quantifiee.position, PositionQ::Relative(_));
                assert!(relative_attendue.is_none_or(|attendue| attendue == relative));
                let mut octets = Vec::new();
                ecrire_pose(&mut octets, &quantifiee);
                assert_eq!(octets.len(), if relative { 12 } else { 18 });
                let mut lecteur = Lecteur { octets: &octets };
                let (position, rotation) = lecteur.pose(relative).unwrap();
                lecteur.fin().unwrap();
                let lue = PoseMorceau {
                    position: position_monde(position, origine),
                    rotation,
                };
                let norme: f32 = lue.rotation.iter().map(|x| x * x).sum();
                assert!((norme - 1.0).abs() < 1e-5, "rotation lue non unitaire : {norme}");
                pire_position = pire_position.max(ecart_position(essai, &lue));
                pire_rotation = pire_rotation.max(ecart_rotation(essai, &lue));
            }
        }
        println!(
            "quantification : {} poses, écart maximal {:.4} mm et {:.6} rad ({:.2} mm au bout d'un mât de 7,7 m)",
            essais.len(),
            pire_position * 1_000.0,
            pire_rotation,
            pire_rotation * 7_700.0
        );
        assert!(pire_position <= ECART_POSITION_M);
        assert!(pire_rotation <= ECART_ROTATION_RAD);

        // Valeurs refusées à l'écriture.
        for mauvaise in [
            pose(f64::NAN, 0.0, 0.0, 0.0),
            pose(f64::INFINITY, 0.0, 0.0, 0.0),
            pose(3.0e6, 0.0, 0.0, 0.0),
            PoseMorceau {
                position: [0.0; 3],
                rotation: [0.0; 4],
            },
            PoseMorceau {
                position: [0.0; 3],
                rotation: [f32::NAN, 0.0, 0.0, 1.0],
            },
        ] {
            assert_eq!(quantifier_pose(&mauvaise, [0; 3]), None);
        }
        // Valeurs refusées à la lecture : bit en trop, composantes d'un quaternion qui n'est pas unitaire.
        assert_eq!(rotation_de(1 << 47), None);
        assert_eq!(rotation_de(0x7FFF | (0x7FFF << 15) | (0x7FFF << 30)), None);
        assert!(rotation_de(quantifier_rotation([0.0, 0.0, 0.0, 1.0]).unwrap()).is_some());
    }

    #[test]
    fn tailles_des_messages() {
        let mut banc = Banc::new();
        let mut proche = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.client(2, 610.0, 10.0);
        banc.avancer(&[]);
        let zone = banc.trames_de(1);
        assert_eq!(zone.fiable.len(), ENTETE + 6);
        assert!(zone.poses.is_empty() && zone.effets.is_empty());
        proche.recevoir(&zone.fiable).unwrap();
        banc.trames_de(2);

        banc.casser(42, 20.0, 20.0);
        banc.avancer(&[]);
        let rupture = banc.trames_de(1);
        let rupture_loin = banc.trames_de(2);
        assert_eq!(rupture.fiable.len(), ENTETE + 28);
        assert_eq!(rupture.effets.len(), ENTETE + TAILLE_EFFET);
        assert_eq!(rupture_loin.fiable.len(), ENTETE + ENTETE_RESUMES + TAILLE_RESUME);
        assert!(rupture_loin.effets.is_empty() && rupture_loin.poses.is_empty());

        banc.avancer(&[(Id(42), MAT, pose(20.5, 3.0, 20.0, 0.4))]);
        let vol = banc.trames_de(1);
        assert!(vol.fiable.is_empty() && vol.effets.is_empty());
        assert_eq!(vol.poses.len(), ENTETE + POSE_RELATIVE);
        assert!(
            banc.trames_de(2).is_empty(),
            "aucune pose pour un client lointain"
        );

        banc.changer(42, EtatMorceau::Endormi(pose(24.0, 0.15, 20.0, 1.57)));
        banc.avancer(&[]);
        let sommeil = banc.trames_de(1);
        assert_eq!(sommeil.fiable.len(), ENTETE + 40);
        assert!(
            banc.trames_de(2).is_empty(),
            "le sommeil d'une pièce ne se voit pas de loin"
        );

        banc.remettre(42);
        banc.avancer(&[]);
        let remise = banc.trames_de(1);
        assert_eq!(remise.fiable.len(), ENTETE + 18);
        assert_eq!(banc.trames_de(2).fiable.len(), ENTETE + 18);

        // Plus grand état : 32 pièces endormies à plus de 32 m de l'objet. Écrit à la main, lu par le client.
        let mut maximum = Vec::new();
        ecrire_entete(&mut maximum, TYPE_FIABLE, 9);
        maximum[PLACE_NOMBRE] = 1;
        maximum.push(OP_ETAT);
        maximum.extend_from_slice(&77_u64.to_le_bytes());
        maximum.extend_from_slice(&5_u16.to_le_bytes());
        maximum.extend_from_slice(&7_u16.to_le_bytes());
        ecrire_cellule(&mut maximum, Cellule { x: 0, z: 0 });
        maximum.push(EtatObjet::Casse.code());
        maximum.extend_from_slice(&[0, 0, 0, 0]);
        maximum.extend_from_slice(&SANS_NOM.to_le_bytes());
        maximum.push(0);
        maximum.push(32);
        for numero in 1..=32_u8 {
            maximum.push(numero);
            maximum.push(PIECE_ENDORMIE_ABSOLUE);
            let loin = quantifier_pose(&pose(40.0 + f64::from(numero), 0.2, 5.0, 0.1), [0; 3]).unwrap();
            assert!(matches!(loin.position, PositionQ::Absolue(_)));
            ecrire_pose(&mut maximum, &loin);
        }
        assert_eq!(maximum.len(), ENTETE + 666);
        assert!(maximum.len() <= TRAME_MAX);
        assert_eq!(proche.recevoir(&maximum).unwrap().appliques, 1);
        assert_eq!(proche.ligne(Id(77)).unwrap().morceaux.len(), 32);

        println!(
            "tailles (octets) : en-tête de trame {ENTETE} ; demande du client {}",
            DEMANDE.len()
        );
        println!("  trame fiable, zone seule : {}", zone.fiable.len());
        println!(
            "  trame fiable, lampadaire cassé, pièce libre : {} ; pièce endormie : {} ; objet remis : {}",
            rupture.fiable.len(),
            sommeil.fiable.len(),
            remise.fiable.len()
        );
        println!(
            "  trame fiable, 32 pièces endormies en position absolue : {}",
            maximum.len()
        );
        println!(
            "  trame fiable, résumé d'un objet lointain : {} ({TAILLE_RESUME} par objet de plus dans la cellule)",
            rupture_loin.fiable.len()
        );
        println!(
            "  trame de 1 pose : {} ({POSE_RELATIVE} par pose, {TAILLE_POSE} en position absolue) ; trame de 1 effet : {} \
             ({TAILLE_EFFET} par effet)",
            vol.poses.len(),
            rupture.effets.len()
        );
    }

    #[test]
    fn deux_clients_rupture_sommeil_remise() {
        let mut banc = Banc::new();
        let (mut a, mut b) = (Recepteur::new(), Recepteur::new());
        banc.client(1, 10.0, 10.0);
        banc.client(2, 150.0, -30.0);
        banc.pas(&[], &mut [(1, &mut a), (2, &mut b)]);
        assert_eq!(a.zone(), Some((Cellule { x: 0, z: 0 }, RAYON_RESUME)));
        assert_eq!(b.zone(), Some((Cellule { x: 1, z: -1 }, RAYON_RESUME)));

        // Rupture : les deux clients reçoivent l'état et l'effet.
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut a), (2, &mut b)]);
        for (recepteur, x, z) in [(&mut a, 10.0, 10.0), (&mut b, 150.0, -30.0)] {
            verifier_accord(recepteur, &banc.table, x, z, RAYON_RESUME);
            assert_eq!(recepteur.etat(Id(42)), EtatObjet::Casse);
            let ligne = recepteur.ligne(Id(42)).unwrap();
            assert_eq!(
                ligne.version(),
                Some(Version {
                    generation: 0,
                    revision: 1
                })
            );
            assert_eq!(ligne.morceaux[&MAT], EtatMorceau::Libre);
            assert_eq!(
                recepteur.pose(Id(42), MAT),
                None,
                "pièce libre sans pose : à la place de l'objet"
            );
            let effets = recepteur.prendre_effets();
            assert_eq!(effets.len(), 1);
            assert_eq!(
                (effets[0].id, effets[0].generation, effets[0].tick),
                (Id(42), 0, 2)
            );
            assert_eq!(effets[0].impulsion_ns, 8_000.0);
            assert!(
                (effets[0].position[0] - 20.0).abs() < 0.001 && (effets[0].position[1] - 0.5).abs() < 0.001
            );
            assert_eq!(recepteur.prendre_modifies().objets, [Id(42)]);
        }
        assert_eq!(graine_effet(Id(42), 0), graine_effet(Id(42), 0));
        assert_ne!(graine_effet(Id(42), 0), graine_effet(Id(42), 1));

        // Chute : les poses suivent.
        for k in 0..10 {
            let vol = pose(
                20.0 + 0.1 * f64::from(k),
                3.0 - 0.2 * f64::from(k),
                20.0,
                0.1 * k as f32,
            );
            let recus = banc.pas(&[(Id(42), MAT, vol)], &mut [(1, &mut a), (2, &mut b)]);
            assert_eq!(recus[0][1].appliques, 1);
            assert!(poses_proches(&a.pose(Id(42), MAT).unwrap(), &vol));
            assert!(poses_proches(&b.pose(Id(42), MAT).unwrap(), &vol));
        }

        // Sommeil : la pose finale vient de l'état.
        let finale = pose(21.4, 0.15, 20.3, std::f32::consts::FRAC_PI_2);
        banc.changer(42, EtatMorceau::Endormi(finale));
        banc.pas(&[], &mut [(1, &mut a), (2, &mut b)]);
        verifier_accord(&a, &banc.table, 10.0, 10.0, RAYON_RESUME);
        verifier_accord(&b, &banc.table, 150.0, -30.0, RAYON_RESUME);
        assert!(poses_proches(&a.pose(Id(42), MAT).unwrap(), &finale));
        assert_eq!(a.ligne(Id(42)).unwrap().revision, Some(2));

        // Remise : l'objet revient à l'état de la carte chez les deux clients.
        banc.remettre(42);
        banc.pas(&[], &mut [(1, &mut a), (2, &mut b)]);
        for recepteur in [&a, &b] {
            assert_eq!(recepteur.etat(Id(42)), EtatObjet::Intact);
            assert!(recepteur.is_empty());
            assert_eq!(recepteur.intacts[&Id(42)].0, banc.table.generation());
        }

        // Seconde vie : la nouvelle ligne remplace la marque de l'objet intact.
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut a), (2, &mut b)]);
        verifier_accord(&a, &banc.table, 10.0, 10.0, RAYON_RESUME);
        verifier_accord(&b, &banc.table, 150.0, -30.0, RAYON_RESUME);
        assert_eq!(a.ligne(Id(42)).unwrap().generation, 1);
        assert_eq!(
            a.prendre_effets().len(),
            1,
            "une rupture nouvelle donne un effet nouveau"
        );
        assert_eq!(a.compteurs().trames_refusees + b.compteurs().trames_refusees, 0);
    }

    #[test]
    fn reconnexion_et_joueur_tardif() {
        let mut banc = Banc::new();
        let (mut a, mut b) = (Recepteur::new(), Recepteur::new());
        banc.client(1, 10.0, 10.0);
        banc.client(2, 60.0, 60.0);
        banc.pas(&[], &mut [(1, &mut a), (2, &mut b)]);
        banc.casser(1, 20.0, 20.0);
        banc.casser(2, 40.0, 20.0);
        banc.pas(&[], &mut [(1, &mut a), (2, &mut b)]);
        banc.changer(1, EtatMorceau::Endormi(pose(22.0, 0.15, 20.0, 1.5)));
        banc.pas(&[], &mut [(1, &mut a), (2, &mut b)]);
        verifier_accord(&b, &banc.table, 60.0, 60.0, RAYON_RESUME);

        // Le client 2 part. Le monde change sans lui : remise, rupture, pièce en vol.
        assert!(banc.diffusion.retirer_client(IdClient(2)));
        banc.remettre(2);
        banc.casser(3, 60.0, 20.0);
        let vol = [(Id(3), MAT, pose(60.2, 2.0, 20.0, 0.5))];
        for _ in 0..3 {
            banc.pas(&vol, &mut [(1, &mut a)]);
        }
        let avant = banc.octets[&2];

        // Reconnexion : un récepteur neuf, l'état de la zone sans le demander, aucun effet passé.
        let mut b = Recepteur::new();
        banc.client(2, 60.0, 60.0);
        let recus = banc.pas(&vol, &mut [(1, &mut a), (2, &mut b)]);
        assert_eq!(
            recus[1][0].appliques, 2,
            "les deux objets cassés arrivent au premier pas"
        );
        verifier_accord(&a, &banc.table, 10.0, 10.0, RAYON_RESUME);
        verifier_accord(&b, &banc.table, 60.0, 60.0, RAYON_RESUME);
        assert_eq!(b.etat(Id(2)), EtatObjet::Intact);
        assert_eq!(b.compteurs().effets_recus, 0);
        assert!(poses_proches(&b.pose(Id(3), MAT).unwrap(), &vol[0].2));
        assert_eq!(
            a.lignes().map(|(id, l)| (id, l.version())).collect::<Vec<_>>(),
            b.lignes().map(|(id, l)| (id, l.version())).collect::<Vec<_>>()
        );
        let reconnexion: usize = (0..3).map(|i| banc.octets[&2][i] - avant[i]).sum();

        // Joueur tardif : même état, aucun effet.
        let mut c = Recepteur::new();
        banc.client(3, 30.0, 30.0);
        banc.pas(&vol, &mut [(1, &mut a), (2, &mut b), (3, &mut c)]);
        verifier_accord(&c, &banc.table, 30.0, 30.0, RAYON_RESUME);
        assert_eq!(c.compteurs().effets_recus, 0);
        assert!(c.prendre_effets().is_empty());
        println!(
            "reconnexion (2 objets cassés, 1 pièce en vol) : {reconnexion} octets au premier pas ; joueur tardif : {:?}",
            banc.octets[&3]
        );
    }

    #[test]
    fn zones_proche_resume_et_hors_zone() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 5_020.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let avant = banc.octets[&1];

        // Hors de la zone (5 km) : rien, pas un octet.
        banc.casser(42, 20.0, 20.0);
        let vol = [(Id(42), MAT, pose(20.5, 3.0, 20.0, 0.3))];
        for _ in 0..5 {
            banc.pas(&vol, &mut [(1, &mut r)]);
        }
        assert_eq!(banc.octets[&1], avant, "hors de la zone : 0 octet");
        assert!(r.is_empty());

        // Zone du résumé (600 m) : l'objet est connu cassé, sans pièce, sans pose, sans effet.
        banc.placer(1, 620.0, 20.0);
        banc.pas(&vol, &mut [(1, &mut r)]);
        let ligne = r.ligne(Id(42)).unwrap();
        assert_eq!((ligne.generation, ligne.revision, ligne.retire), (0, None, false));
        assert!(ligne.morceaux.is_empty());
        assert_eq!(r.pose(Id(42), MAT), None);
        assert_eq!(
            (banc.octets[&1][1], banc.octets[&1][2]),
            (0, 0),
            "ni pose ni effet au loin"
        );
        verifier_accord(&r, &banc.table, 620.0, 20.0, RAYON_RESUME);

        // Zone proche. La trame des poses arrive avant l'état : la pose est ignorée, l'état passe, la pose
        // du pas suivant est appliquée.
        banc.placer(1, 120.0, 20.0);
        banc.avancer(&vol);
        let trames = banc.trames_de(1);
        assert!(!trames.fiable.is_empty() && !trames.poses.is_empty());
        assert_eq!(
            r.recevoir(&trames.poses).unwrap(),
            Recu {
                appliques: 0,
                ignores: 1
            }
        );
        r.recevoir(&trames.fiable).unwrap();
        assert_eq!(r.ligne(Id(42)).unwrap().revision, Some(1));
        assert_eq!(r.pose(Id(42), MAT), None);
        banc.pas(&vol, &mut [(1, &mut r)]);
        assert!(poses_proches(&r.pose(Id(42), MAT).unwrap(), &vol[0].2));
        verifier_accord(&r, &banc.table, 120.0, 20.0, RAYON_RESUME);

        // Retour dans la zone du résumé : le client oublie les pièces, pas l'objet.
        banc.placer(1, 620.0, 20.0);
        banc.pas(&vol, &mut [(1, &mut r)]);
        let ligne = r.ligne(Id(42)).unwrap();
        assert_eq!(ligne.revision, None);
        assert!(ligne.morceaux.is_empty());
        assert_eq!(r.pose(Id(42), MAT), None);

        // Toutes les pièces retirées : le changement se voit de loin.
        banc.changer(42, EtatMorceau::Retire);
        banc.pas(&[], &mut [(1, &mut r)]);
        assert!(r.ligne(Id(42)).unwrap().retire);
        verifier_accord(&r, &banc.table, 620.0, 20.0, RAYON_RESUME);

        // Sortie de la zone : le client oublie l'objet.
        banc.placer(1, 5_020.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        assert!(r.is_empty());
        assert_eq!(r.compteurs().trames_refusees, 0);

        // Position non finie : refusée, la zone ne change pas.
        assert_eq!(
            banc.diffusion.placer_client(IdClient(1), [f64::NAN, 0.0, 0.0]),
            Err(ErreurReseau::Position)
        );
    }

    #[test]
    fn rayon_du_resume_reglable() {
        assert_eq!(Diffusion::avec_rayon_resume(0).rayon_resume(), RAYON_PROCHE);
        assert_eq!(Diffusion::avec_rayon_resume(200).rayon_resume(), RAYON_RESUME_MAX);
        let mut banc = Banc::avec(Diffusion::avec_rayon_resume(5));
        let mut r = Recepteur::new();
        banc.client(1, 620.0, 20.0);
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        assert_eq!(r.zone(), Some((Cellule { x: 6, z: 0 }, 5)));
        assert!(r.is_empty(), "600 m : hors d'une zone de 5 cellules");
        banc.placer(1, 520.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        assert_eq!(r.ligne(Id(42)).unwrap().revision, None);
    }

    #[test]
    fn inondation_500_ruptures_bornee_par_tick() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 250.0, 250.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        for i in 0..500_u32 {
            let (x, z) = (10.0 + 19.0 * f64::from(i % 25), 10.0 + 24.0 * f64::from(i / 25));
            banc.casser(u64::from(i) + 1, x, z);
        }
        let mut ticks = 0;
        let mut file_max = 0;
        let mut trame_max = 0;
        while r.len() < 500 {
            let avant = banc.octets[&1][0];
            let recus = banc.pas(&[], &mut [(1, &mut r)]);
            ticks += 1;
            assert!(recus[0][0].appliques as usize <= ETATS_PAR_TICK);
            file_max = file_max.max(banc.diffusion.file(IdClient(1)).unwrap());
            trame_max = trame_max.max(banc.octets[&1][0] - avant);
            assert!(ticks <= 40, "l'état n'arrive pas");
        }
        verifier_accord(&r, &banc.table, 250.0, 250.0, RAYON_RESUME);
        assert_eq!(ticks, 500_usize.div_ceil(ETATS_PAR_TICK));
        assert!(file_max <= FILE_MAX);
        assert_eq!(r.prendre_effets().len(), EFFETS_PAR_TICK);
        assert_eq!(
            banc.diffusion.compteurs().effets_perdus,
            500 - EFFETS_PAR_TICK as u64
        );
        assert_eq!(banc.diffusion.compteurs().debordements, 0);
        println!(
            "500 ruptures au même tick, 1 client proche : {ticks} ticks, {} octets fiables, plus grande trame {trame_max}, \
             file au plus {file_max}, effets : {} octets",
            banc.octets[&1][0], banc.octets[&1][2]
        );
    }

    #[test]
    fn file_pleine_la_zone_est_parcourue_de_nouveau() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 50.0, 50.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let place = |i: u64| (-950.0 + 45.0 * (i % 45) as f64, -950.0 + 45.0 * (i / 45) as f64);
        // 2 000 ruptures dans la zone, en deux pas (la table publie 1 365 ruptures par pas au plus).
        for i in 0..1_000 {
            let (x, z) = place(i);
            banc.casser(i + 1, x, z);
        }
        banc.pas(&[], &mut [(1, &mut r)]);
        let connus: Vec<Id> = r.lignes().map(|(id, _)| id).collect();
        assert!(!connus.is_empty());
        for i in 1_000..2_000 {
            let (x, z) = place(i);
            banc.casser(i + 1, x, z);
        }
        let mut ticks = 1;
        let mut remis = BTreeSet::new();
        loop {
            // Pendant le parcours : des objets sont remis, un autre casse.
            if ticks == 5 {
                for id in [connus[0].0, 500, 1_500, 1_999] {
                    banc.remettre(id);
                    remis.insert(Id(id));
                }
                banc.casser(5_000, 60.0, 60.0);
            }
            let recus = banc.pas(&[], &mut [(1, &mut r)]);
            ticks += 1;
            assert!(recus[0][0].appliques as usize <= ETATS_PAR_TICK + RESUMES_PAR_TICK);
            // Aucun retour à l'intact : un objet connu avant le parcours reste connu, sauf s'il est remis.
            for id in &connus {
                assert!(
                    remis.contains(id) || r.ligne(*id).is_some(),
                    "objet {id:?} oublié au tick {ticks}"
                );
            }
            if banc.trames.is_empty() && ticks > 6 {
                break;
            }
            assert!(ticks < 300, "le parcours ne finit pas");
        }
        assert_eq!(banc.diffusion.compteurs().debordements, 1);
        assert_eq!(banc.table.len(), 2_000 - 4 + 1);
        verifier_accord(&r, &banc.table, 50.0, 50.0, RAYON_RESUME);
        for id in &remis {
            assert_eq!(r.etat(*id), EtatObjet::Intact);
        }
        assert_eq!(r.compteurs().trames_refusees, 0);
        println!(
            "2 000 ruptures en 2 pas, file pleine (1 débordement) : état complet du client en {ticks} ticks, {} octets fiables",
            banc.octets[&1][0]
        );
    }

    #[test]
    fn doublon_rejeu_et_ancienne_version_ignores() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let p3 = pose(20.2, 2.5, 20.0, 0.2);
        let p4 = pose(20.6, 1.5, 20.0, 0.6);
        banc.pas(&[(Id(42), MAT, p3)], &mut [(1, &mut r)]);
        banc.pas(&[(Id(42), MAT, p4)], &mut [(1, &mut r)]);
        // Journal : zone, état (0,1), effet, pose du tick 3, pose du tick 4.
        let journal = banc.journal.clone();
        assert_eq!(journal.len(), 5);
        let (etat_1, effet, pose_3, pose_4) = (&journal[1], &journal[2], &journal[3], &journal[4]);

        // Doublons : ignorés, rien ne change.
        let avant = photo(&r);
        let ignore = Recu {
            appliques: 0,
            ignores: 1,
        };
        assert_eq!(r.recevoir(etat_1).unwrap(), ignore);
        assert_eq!(r.recevoir(effet).unwrap(), ignore);
        assert_eq!(r.recevoir(pose_4).unwrap(), ignore);
        assert_eq!(
            r.recevoir(pose_3).unwrap(),
            ignore,
            "pose plus ancienne que la dernière pose"
        );
        assert_eq!(photo(&r), avant);
        assert!(poses_proches(&r.pose(Id(42), MAT).unwrap(), &p4));

        // Sommeil, puis réveil : la pièce repart de sa pose de sommeil ; une pose d'avant est ignorée.
        let finale = pose(21.0, 0.15, 20.0, 1.57);
        banc.changer(42, EtatMorceau::Endormi(finale));
        banc.pas(&[], &mut [(1, &mut r)]);
        assert_eq!(
            r.recevoir(pose_4).unwrap(),
            ignore,
            "pièce endormie : pose ignorée"
        );
        banc.changer(42, EtatMorceau::Libre);
        banc.pas(&[], &mut [(1, &mut r)]);
        assert_eq!(r.ligne(Id(42)).unwrap().revision, Some(3));
        assert!(poses_proches(&r.pose(Id(42), MAT).unwrap(), &finale));
        assert_eq!(
            r.recevoir(pose_4).unwrap(),
            ignore,
            "pose plus ancienne que le dernier état"
        );
        assert!(poses_proches(&r.pose(Id(42), MAT).unwrap(), &finale));

        // Remise, puis seconde vie.
        banc.remettre(42);
        banc.pas(&[], &mut [(1, &mut r)]);
        let etat_intact = banc.journal.last().unwrap().clone();
        assert_eq!(
            r.recevoir(etat_1).unwrap(),
            ignore,
            "état d'une vie passée, objet intact"
        );
        assert_eq!(r.etat(Id(42)), EtatObjet::Intact);
        assert_eq!(r.recevoir(effet).unwrap(), ignore, "effet d'une vie passée");
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let avant = photo(&r);
        assert_eq!(
            r.recevoir(etat_1).unwrap(),
            ignore,
            "état d'une vie passée, objet cassé de nouveau"
        );
        assert_eq!(
            r.recevoir(&etat_intact).unwrap(),
            ignore,
            "remise d'avant la ligne connue"
        );
        assert_eq!(r.recevoir(pose_4).unwrap(), ignore, "pose d'une autre génération");
        assert_eq!(photo(&r), avant);
        assert_eq!(r.ligne(Id(42)).unwrap().generation, 1);
        assert_eq!(r.compteurs().trames_refusees, 0);
        assert!(r.compteurs().etats_ignores >= 4 && r.compteurs().poses_ignorees >= 5);
    }

    #[test]
    fn generation_qui_reboucle() {
        let mut banc = Banc::new();
        // 65 530 vies de l'objet avant l'arrivée du client : la génération de la table approche de 65 535.
        for _ in 0..65_530 {
            banc.casser(42, 20.0, 20.0);
            banc.remettre(42);
            banc.table.publier();
        }
        assert_eq!(banc.table.generation(), 65_530);
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        for _ in 0..20 {
            banc.casser(42, 20.0, 20.0);
            banc.pas(&[], &mut [(1, &mut r)]);
            verifier_accord(&r, &banc.table, 10.0, 10.0, RAYON_RESUME);
            banc.changer(42, EtatMorceau::Endormi(pose(21.0, 0.15, 20.0, 1.0)));
            banc.pas(&[], &mut [(1, &mut r)]);
            verifier_accord(&r, &banc.table, 10.0, 10.0, RAYON_RESUME);
            banc.remettre(42);
            banc.pas(&[], &mut [(1, &mut r)]);
            assert_eq!(r.etat(Id(42)), EtatObjet::Intact);
        }
        assert_eq!(banc.table.generation(), 14, "la génération a rebouclé");
        assert_eq!(r.compteurs().etats_ignores, 0);
        assert_eq!(r.compteurs().trames_refusees, 0);
    }

    #[test]
    fn trame_non_valide_refusee_en_entier() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        banc.casser(1, 20.0, 20.0);
        banc.casser(2, 40.0, 20.0);
        banc.changer(2, EtatMorceau::Endormi(pose(41.0, 0.15, 20.0, 1.0)));
        banc.avancer(&[(Id(1), MAT, pose(20.5, 2.0, 20.0, 0.3))]);
        let trames = banc.trames_de(1);
        let depart = photo(&r);
        let mut refus = 0;

        // Chaque trame, coupée à chaque longueur : refusée, rien ne change (le premier état non plus).
        for trame in [&trames.fiable, &trames.poses, &trames.effets] {
            for longueur in 0..trame.len() {
                assert!(r.recevoir(&trame[..longueur]).is_err(), "longueur {longueur}");
                refus += 1;
                assert_eq!(photo(&r), depart);
            }
            let mut longue = trame.clone();
            longue.push(0);
            assert!(r.recevoir(&longue).is_err());
            refus += 1;
        }
        let mut longue = trames.fiable.clone();
        longue.push(0);
        assert_eq!(r.recevoir(&longue), Err(ErreurTrame::OctetsEnTrop));
        let mut autre_version = trames.fiable.clone();
        autre_version[1] = VERSION_PROTOCOLE + 1;
        assert_eq!(
            r.recevoir(&autre_version),
            Err(ErreurTrame::VersionProtocole(VERSION_PROTOCOLE + 1))
        );
        let mut operation_inconnue = trames.fiable.clone();
        operation_inconnue[ENTETE] = 9;
        assert_eq!(
            r.recevoir(&operation_inconnue),
            Err(ErreurTrame::Code {
                champ: "opération",
                valeur: 9
            })
        );
        assert_eq!(
            r.recevoir(&[TYPE_DEMANDE, VERSION_PROTOCOLE]),
            Err(ErreurTrame::Type(TYPE_DEMANDE))
        );
        assert_eq!(
            r.recevoir(&[TYPE_FIABLE; TRAME_MAX + 1]),
            Err(ErreurTrame::Taille(TRAME_MAX + 1))
        );
        refus += 5;

        // État complet d'un objet hors de la zone proche (cellule 5, 0) : refusé.
        let mut hors_zone = trames.fiable.clone();
        let place_cellule = ENTETE + 1 + 8 + 2 + 2;
        hors_zone[place_cellule..place_cellule + 2].copy_from_slice(&5_i16.to_le_bytes());
        assert_eq!(r.recevoir(&hors_zone), Err(ErreurTrame::HorsZone));
        refus += 1;
        // Un client sans zone annoncée refuse tout état.
        assert_eq!(
            Recepteur::new().recevoir(&trames.fiable),
            Err(ErreurTrame::HorsZone)
        );

        assert_eq!(photo(&r), depart);
        assert_eq!(r.compteurs().trames_refusees, refus);

        // Les trames entières passent, et le client demande l'état après les refus.
        assert_eq!(r.recevoir(&trames.fiable).unwrap().appliques, 2);
        assert_eq!(r.recevoir(&trames.poses).unwrap().appliques, 1);
        assert_eq!(r.recevoir(&trames.effets).unwrap().appliques, 2);
        verifier_accord(&r, &banc.table, 10.0, 10.0, RAYON_RESUME);
        assert_eq!(r.demande(100), Some(DEMANDE));
        assert_eq!(r.demande(100 + DELAI_DEMANDE_TICKS - 1), None);
        assert_eq!(r.demande(100 + DELAI_DEMANDE_TICKS), Some(DEMANDE));
    }

    #[test]
    fn cent_mille_trames_hostiles() {
        // Corpus de trames valides : zone, états, résumés, poses, effets, remise.
        let mut banc = Banc::new();
        let (mut r, mut loin) = (Recepteur::new(), Recepteur::new());
        banc.client(1, 10.0, 10.0);
        banc.client(2, 610.0, 10.0);
        banc.pas(&[], &mut [(1, &mut r), (2, &mut loin)]);
        for (id, x) in [(1, 20.0), (2, 40.0), (3, 60.0)] {
            banc.casser(id, x, 20.0);
        }
        banc.pas(&[], &mut [(1, &mut r), (2, &mut loin)]);
        let vol = [
            (Id(1), MAT, pose(20.5, 2.0, 20.0, 0.3)),
            (Id(2), MAT, pose(40.5, 2.0, 20.0, 0.7)),
        ];
        banc.pas(&vol, &mut [(1, &mut r), (2, &mut loin)]);
        banc.changer(1, EtatMorceau::Endormi(pose(21.0, 0.15, 20.0, 1.0)));
        banc.remettre(3);
        banc.pas(&vol[1..], &mut [(1, &mut r), (2, &mut loin)]);
        let corpus = banc.journal.clone();
        assert!(corpus.len() >= 8);
        let table = banc.table.clone();
        let depart = r.clone();

        let mut alea = Alea(0x0BAD_C0DE_2026_1219);
        let (mut refusees, mut acceptees, mut compteur_des_refus) = (0_u64, 0_u64, 0_u64);
        let (mut refus_serveur, mut demandes) = (0_u32, 0_u32);
        for i in 0..100_000_u64 {
            // Le client repart souvent du même état : la comparaison après un refus reste rapide.
            if i % 50 == 0 {
                compteur_des_refus += r.compteurs().trames_refusees;
                r = depart.clone();
            }
            let trame: Vec<u8> = match i % 4 {
                // Octets au hasard, de 0 à 1 300 octets.
                0 => (0..alea.sous(1_301)).map(|_| alea.suivant() as u8).collect(),
                // En-tête valide, contenu au hasard, avec beaucoup de codes d'opération connus.
                1 => {
                    let mut t = vec![1 + alea.sous(3) as u8, VERSION_PROTOCOLE];
                    t.extend_from_slice(&(alea.suivant() as u32).to_le_bytes());
                    t.push(1 + alea.sous(4) as u8);
                    for _ in 0..alea.sous(160) {
                        let connu = alea.sous(3) == 0;
                        t.push(if connu {
                            alea.sous(6) as u8
                        } else {
                            alea.suivant() as u8
                        });
                    }
                    t
                }
                // Trame valide, 1 à 3 octets changés.
                2 => {
                    let mut t = corpus[alea.sous(corpus.len())].clone();
                    for _ in 0..=alea.sous(3) {
                        let place = alea.sous(t.len());
                        t[place] = alea.suivant() as u8;
                    }
                    t
                }
                // Trame valide coupée, parfois suivie d'octets au hasard.
                _ => {
                    let mut t = corpus[alea.sous(corpus.len())].clone();
                    t.truncate(alea.sous(t.len()));
                    if alea.sous(4) == 0 {
                        t.extend((0..alea.sous(40)).map(|_| alea.suivant() as u8));
                    }
                    t
                }
            };

            // Client : une erreur, sans effet ; ou une trame valide, dans les bornes.
            let avant = photo(&r);
            match r.recevoir(&trame) {
                Ok(_) => acceptees += 1,
                Err(_) => {
                    refusees += 1;
                    assert_eq!(photo(&r), avant, "trame {i} refusée, mais l'état a changé");
                }
            }
            assert!(r.lignes.len() <= LIGNES_MAX && r.intacts.len() <= INTACTS_MAX);
            assert!(r.effets.len() <= EFFETS_EN_ATTENTE_MAX && r.effets_vus.len() <= EFFETS_VUS_MAX);
            assert!(r.modifies.len() <= MODIFIES_MAX);
            assert!(r.lignes.values().all(|l| l.morceaux.len() <= MORCEAUX_MAX));

            // Serveur : tout est refusé, sauf la demande. La table n'est pas un paramètre.
            match banc.diffusion.recevoir(IdClient(1), &trame, 1_000 + i) {
                Ok(()) => {
                    demandes += 1;
                    assert_eq!(trame, DEMANDE);
                }
                Err(_) => refus_serveur += 1,
            }
        }
        compteur_des_refus += r.compteurs().trames_refusees;
        assert_eq!(depart.compteurs().trames_refusees, 0);
        assert_eq!(compteur_des_refus, refusees, "chaque refus est compté");
        assert_eq!(refusees + acceptees, 100_000);
        assert!(refusees > 75_000, "{refusees} trames refusées seulement");
        assert_eq!(banc.diffusion.refus(IdClient(1)), Some(refus_serveur));
        assert_eq!(u64::from(refus_serveur + demandes), 100_000);
        assert_eq!(banc.table, table, "aucune trame ne change la table");
        println!(
            "100 000 trames hostiles : client {refusees} refusées, {acceptees} valides ; serveur {refus_serveur} refusées, \
             {demandes} demandes acceptées"
        );
    }

    #[test]
    fn demandes_limitees_en_debit() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let table = banc.table.clone();
        let client = IdClient(1);
        let diffusion = &mut banc.diffusion;

        assert_eq!(diffusion.recevoir(client, &DEMANDE, 10), Ok(()));
        assert_eq!(
            diffusion.recevoir(client, &DEMANDE, 11),
            Err(ErreurReseau::DemandeTropTot { reste: 149 })
        );
        assert_eq!(
            diffusion.recevoir(client, &DEMANDE, 11),
            Err(ErreurReseau::TropDeMessages)
        );
        let mut acceptees = 1_u32;
        let mut refusees = 2_u32;
        // Rafale : 10 demandes par tick pendant 300 ticks.
        for tick in 12..312 {
            for _ in 0..10 {
                match diffusion.recevoir(client, &DEMANDE, tick) {
                    Ok(()) => acceptees += 1,
                    Err(_) => refusees += 1,
                }
            }
        }
        assert_eq!(acceptees, 3, "ticks 10, 160 et 310");
        assert_eq!(diffusion.refus(client), Some(refusees));
        assert_eq!(diffusion.compteurs().demandes_acceptees, 3);

        // Tout autre message vers le serveur est refusé.
        let valide = banc.journal[0].clone();
        let mut tick = 1_000;
        let messages: [&[u8]; 9] = [
            &[],
            &[TYPE_DEMANDE],
            &[TYPE_DEMANDE, VERSION_PROTOCOLE, 0],
            &[TYPE_DEMANDE, VERSION_PROTOCOLE + 1],
            &[TYPE_FIABLE, VERSION_PROTOCOLE],
            &[TYPE_POSES, VERSION_PROTOCOLE],
            &[TYPE_EFFETS, VERSION_PROTOCOLE],
            &[0, 0],
            &valide,
        ];
        for message in messages {
            tick += 1;
            let resultat = banc.diffusion.recevoir(client, message, tick);
            assert!(
                matches!(resultat, Err(ErreurReseau::Trame(_))),
                "{message:?} : {resultat:?}"
            );
        }
        assert_eq!(
            banc.diffusion.recevoir(IdClient(9), &DEMANDE, 2_000),
            Err(ErreurReseau::ClientInconnu)
        );
        assert_eq!(banc.table, table);

        // Clients : doublon refusé, plafond tenu.
        assert_eq!(
            banc.diffusion.ajouter_client(client),
            Err(ErreurReseau::ClientPresent)
        );
        for c in 2..=CLIENTS_MAX as u64 {
            banc.diffusion.ajouter_client(IdClient(c)).unwrap();
        }
        assert_eq!(
            banc.diffusion.ajouter_client(IdClient(5_000)),
            Err(ErreurReseau::TropDeClients)
        );
        assert_eq!(banc.diffusion.nombre_clients(), CLIENTS_MAX);
    }

    #[test]
    fn balayage_apres_une_trame_perdue() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        banc.casser(1, 20.0, 20.0);
        banc.casser(2, 40.0, 20.0);
        banc.casser(3, 620.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        assert_eq!(r.len(), 3);
        assert_eq!(r.demande(banc.tick), None, "aucune demande sans trame refusée");

        // Les remises des objets 2 et 3 arrivent dans une trame abîmée : le client garde 3 objets cassés.
        banc.remettre(2);
        banc.remettre(3);
        banc.avancer(&[]);
        let trames = banc.trames_de(1);
        assert!(r.recevoir(&trames.fiable[..trames.fiable.len() - 1]).is_err());
        assert_eq!(r.len(), 3);

        // Le client demande l'état. Le balayage confirme l'objet 1 et supprime les objets 2 et 3.
        let demande = r.demande(banc.tick).unwrap();
        banc.diffusion.recevoir(IdClient(1), &demande, banc.tick).unwrap();
        let mut ticks = 0;
        while r.len() != 1 {
            banc.pas(&[], &mut [(1, &mut r)]);
            ticks += 1;
            assert!(
                r.ligne(Id(1)).is_some(),
                "l'objet 1 ne repasse jamais par l'intact"
            );
            assert!(ticks < 5);
        }
        verifier_accord(&r, &banc.table, 10.0, 10.0, RAYON_RESUME);
        assert_eq!(
            r.demande(banc.tick + 1_000),
            None,
            "le balayage reçu, la demande n'est plus requise"
        );
        let mut modifies = r.prendre_modifies();
        modifies.objets.retain(|id| id.0 != 1);
        assert_eq!(modifies.objets, [Id(2), Id(3)]);
    }

    #[test]
    fn position_relative_et_repli_absolu() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        // Lampadaire en (20, 20), centre de la boîte à 4 m : origine (20, 4, 20).
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let origine = origine_mm(Cellule { x: 0, z: 0 }, 20, 20, 4);
        assert_eq!(r.ligne(Id(42)).unwrap().origine, origine);

        // Pièce à 30 m de l'objet : position relative, 16 octets, même précision.
        let pres = pose(49.5, 6.25, -9.123, 0.4);
        banc.avancer(&[(Id(42), MAT, pres)]);
        let trames = banc.trames_de(1);
        assert_eq!(trames.poses.len(), ENTETE + POSE_RELATIVE);
        assert_eq!(r.recevoir(&trames.poses).unwrap().appliques, 1);
        assert!(poses_proches(&r.pose(Id(42), MAT).unwrap(), &pres));

        // Pièce à 40 m : repli en position absolue, 22 octets.
        let loin = pose(60.0, 6.25, 20.0, 0.4);
        banc.avancer(&[(Id(42), MAT, loin)]);
        let trames = banc.trames_de(1);
        assert_eq!(trames.poses.len(), ENTETE + TAILLE_POSE);
        assert_eq!(r.recevoir(&trames.poses).unwrap().appliques, 1);
        assert!(poses_proches(&r.pose(Id(42), MAT).unwrap(), &loin));

        // Limites exactes : ± 32,767 m et − 32,768 m tiennent ; un millimètre de plus : absolu.
        for (x, relative) in [(52.767, true), (52.768, false), (-12.768, true), (-12.769, false)] {
            let quantifiee = quantifier_pose(&pose(x, 4.0, 20.0, 0.0), origine).unwrap();
            assert_eq!(
                matches!(quantifiee.position, PositionQ::Relative(_)),
                relative,
                "x = {x}"
            );
        }

        // Pose finale à 55 m : état en position absolue (46 octets). Puis à 10 m : position relative (40).
        banc.changer(42, EtatMorceau::Endormi(pose(75.0, 0.15, 20.0, 1.2)));
        banc.avancer(&[]);
        let trames = banc.trames_de(1);
        assert_eq!(trames.fiable.len(), ENTETE + 46);
        r.recevoir(&trames.fiable).unwrap();
        verifier_accord(&r, &banc.table, 10.0, 10.0, RAYON_RESUME);
        banc.changer(42, EtatMorceau::Libre);
        banc.changer(42, EtatMorceau::Endormi(pose(30.0, 0.15, 21.0, 1.2)));
        banc.avancer(&[]);
        let trames = banc.trames_de(1);
        assert_eq!(trames.fiable.len(), ENTETE + 40);
        r.recevoir(&trames.fiable).unwrap();
        verifier_accord(&r, &banc.table, 10.0, 10.0, RAYON_RESUME);

        // Mesure : 20 pièces éveillées près de leur objet, un client proche.
        let mut vol = Vec::new();
        for i in 0..20_u32 {
            let (x, z) = (15.0 + 40.0 * f64::from(i % 5), 15.0 + 40.0 * f64::from(i / 5));
            banc.casser(u64::from(i) + 100, x, z);
            vol.push((Id(u64::from(i) + 100), MAT, pose(x + 2.5, 1.8, z - 1.2, 0.7)));
        }
        while r.len() < 21 {
            banc.pas(&[], &mut [(1, &mut r)]);
        }
        banc.avancer(&vol);
        let trames = banc.trames_de(1);
        assert_eq!(trames.poses.len(), ENTETE + 20 * POSE_RELATIVE);
        assert_eq!(r.recevoir(&trames.poses).unwrap().appliques, 20);
        println!(
            "20 pièces éveillées de 20 objets, nom court et position relative : {} octets par tick, {} octets/s à 30 Hz \
             (position absolue : {} ; sans la génération du nom : {} ; avant les deux leviers : {})",
            trames.poses.len(),
            trames.poses.len() * 30,
            (ENTETE + 20 * TAILLE_POSE) * 30,
            (ENTETE + 20 * 15) * 30,
            (ENTETE + 20 * 29) * 30
        );
    }

    #[test]
    fn nom_court_d_une_seule_vie() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.casser(42, 20.0, 20.0);
        banc.casser(43, 30.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let nom_42 = r.ligne(Id(42)).unwrap().nom.unwrap();
        let nom_43 = r.ligne(Id(43)).unwrap().nom.unwrap();
        assert_ne!(nom_42, nom_43);

        // Une pose de l'objet 42, gardée pour un rejeu.
        let vol = pose(21.0, 3.0, 20.5, 0.3);
        banc.avancer(&[(Id(42), MAT, vol)]);
        let ancienne = banc.trames_de(1).poses;
        assert_eq!(r.recevoir(&ancienne).unwrap().appliques, 1);

        // Remise puis nouvelle rupture : autre génération, autre nom. L'ancien nom n'est pas repris tout de suite.
        banc.remettre(42);
        banc.pas(&[], &mut [(1, &mut r)]);
        assert!(r.ligne(Id(42)).is_none());
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let nouveau = r.ligne(Id(42)).unwrap().nom.unwrap();
        assert!(nouveau != nom_42 && nouveau != nom_43);
        // La pose de l'ancienne vie, rejouée : son nom ne mène plus à une ligne qui le porte. Ignorée.
        let recu = r.recevoir(&ancienne).unwrap();
        assert_eq!((recu.appliques, recu.ignores), (0, 1));
        assert_eq!(r.pose(Id(42), MAT), None);

        // Nom inconnu du client (pose arrivée avant l'état de son objet) : ignorée, sans erreur.
        banc.casser(44, 40.0, 20.0);
        banc.avancer(&[(Id(44), MAT, pose(41.0, 3.0, 20.0, 0.1))]);
        let trames = banc.trames_de(1);
        let recu = r.recevoir(&trames.poses).unwrap();
        assert_eq!((recu.appliques, recu.ignores), (0, 1));
        r.recevoir(&trames.fiable).unwrap();
        // La même trame, encore : l'état est là, mais son tick n'est pas plus ancien que la pose. Appliquée.
        assert_eq!(r.recevoir(&trames.poses).unwrap().appliques, 1);

        // Les noms rendus reviennent après tous les noms neufs : 65 535 noms, jamais deux objets vivants de même nom.
        let mut noms = NomsCourts::default();
        let premier = noms.prendre().unwrap();
        noms.rendre(Some(premier));
        assert_eq!(premier.generation, 0);
        let mut vus = BTreeSet::from([premier.place]);
        for _ in 1..usize::from(SANS_NOM) {
            let nom = noms.prendre().unwrap();
            assert!(
                nom.place != SANS_NOM && nom.generation == 0 && vus.insert(nom.place),
                "nom {nom:?} donné deux fois"
            );
        }
        // La place rendue revient en dernier, avec la génération suivante.
        let repris = NomCourt {
            place: premier.place,
            generation: 1,
        };
        assert_eq!(noms.prendre(), Some(repris));
        assert_eq!(noms.prendre(), None, "plus de nom libre");
        // La génération d'une place reboucle après 256 reprises : 255 reprises de plus, puis une.
        let mut nom = repris;
        for _ in 0..255 {
            noms.rendre(Some(nom));
            nom = noms.prendre().unwrap();
        }
        assert_eq!(nom, premier, "256 reprises : la génération revient à 0");
        assert!(noms.generations.len() <= usize::from(SANS_NOM));

        // Reprise depuis la table : les objets changent de nom, les clients reçoivent les nouveaux noms.
        banc.diffusion.reprendre(&banc.table);
        for _ in 0..4 {
            banc.pas(&[], &mut [(1, &mut r)]);
        }
        let apres = r.ligne(Id(42)).unwrap().nom.unwrap();
        assert_ne!(apres, nouveau);
        let vol = pose(22.0, 2.0, 20.5, 0.6);
        banc.avancer(&[(Id(42), MAT, vol)]);
        let trames = banc.trames_de(1);
        assert_eq!(r.recevoir(&trames.poses).unwrap().appliques, 1);
        assert!(poses_proches(&r.pose(Id(42), MAT).unwrap(), &vol));
    }

    #[test]
    fn nom_court_repris_par_un_autre_objet() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let nom = r.ligne(Id(42)).unwrap().nom.unwrap();
        let vol_42 = pose(21.0, 3.0, 20.5, 0.3);
        banc.pas(&[(Id(42), MAT, vol_42)], &mut [(1, &mut r)]);
        assert!(poses_proches(&r.pose(Id(42), MAT).unwrap(), &vol_42));

        // Le serveur reprend ce nom pour l'objet 43 (cas réel : après 65 535 noms). Le client a encore la
        // ligne 42 avec ce nom.
        banc.diffusion.noms.suivant = SANS_NOM;
        banc.diffusion.noms.rendus = VecDeque::from([nom.place]);
        banc.casser(43, 40.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        // La place est la même, la génération est la suivante.
        let repris = NomCourt {
            place: nom.place,
            generation: nom.generation + 1,
        };
        assert_eq!(r.ligne(Id(43)).unwrap().nom, Some(repris));
        // Une place mène à une seule ligne : la ligne 42 perd le nom.
        assert_eq!(r.ligne(Id(42)).unwrap().nom, None);
        // Une pose sous ce nom va à l'objet 43, jamais à l'objet 42.
        let vol_43 = pose(41.0, 2.0, 20.5, 0.6);
        let recus = banc.pas(&[(Id(43), MAT, vol_43)], &mut [(1, &mut r)]);
        assert_eq!(recus[0][1].appliques, 1);
        assert!(poses_proches(&r.pose(Id(43), MAT).unwrap(), &vol_43));
        assert!(poses_proches(&r.pose(Id(42), MAT).unwrap(), &vol_42));
    }

    /// Limite fermée par la génération du nom (décision de Boss, 2026-12-19) : la place de l'objet 42 passe à
    /// l'objet 43. La trame des poses n'est pas fiable : une pose de 43 arrive avant l'état de 43. Le client a
    /// encore la place chez 42 : la pose est ignorée et comptée, la pièce de 42 ne bouge pas.
    #[test]
    fn pose_d_une_place_reprise_avant_l_etat_du_nouvel_objet() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let nom = r.ligne(Id(42)).unwrap().nom.unwrap();
        let vol_42 = pose(21.0, 3.0, 20.5, 0.3);
        banc.pas(&[(Id(42), MAT, vol_42)], &mut [(1, &mut r)]);
        let avant = r.pose(Id(42), MAT).unwrap();
        assert!(poses_proches(&avant, &vol_42));

        // Le serveur reprend la place pour l'objet 43. Rupture et première pose de 43 au même pas.
        banc.diffusion.noms.suivant = SANS_NOM;
        banc.diffusion.noms.rendus = VecDeque::from([nom.place]);
        banc.casser(43, 40.0, 20.0);
        let vol_43 = pose(41.0, 2.0, 20.5, 0.6);
        banc.avancer(&[(Id(43), MAT, vol_43)]);
        let trames = banc.trames_de(1);
        assert_eq!(trames.poses.len(), ENTETE + POSE_RELATIVE);
        // La pose porte la place de 42 et la génération suivante.
        assert_eq!(trames.poses[ENTETE..ENTETE + 2], nom.place.to_le_bytes());
        assert_eq!(trames.poses[ENTETE + 2], nom.generation + 1);

        // La pose de 43 arrive avant l'état de 43 : ignorée et comptée. La pièce de 42 ne bouge pas.
        let ignorees = r.compteurs().poses_ignorees;
        let recu = r.recevoir(&trames.poses).unwrap();
        assert_eq!((recu.appliques, recu.ignores), (0, 1));
        assert_eq!(r.compteurs().poses_ignorees, ignorees + 1);
        assert_eq!(r.pose(Id(42), MAT), Some(avant));
        assert!(r.ligne(Id(43)).is_none());

        // L'état de 43 arrive : la même trame de poses va à 43. La pièce de 42 ne bouge toujours pas.
        r.recevoir(&trames.fiable).unwrap();
        assert_eq!(r.ligne(Id(42)).unwrap().nom, None);
        assert_eq!(r.recevoir(&trames.poses).unwrap().appliques, 1);
        assert!(poses_proches(&r.pose(Id(43), MAT).unwrap(), &vol_43));
        assert_eq!(r.pose(Id(42), MAT), Some(avant));

        // Contre-épreuve : la même pose avec la génération de la ligne de 42, chez un client qui n'a pas l'état
        // de 43, bouge la pièce de 42. La génération est donc la seule parade de ce cas.
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        let nom = r.ligne(Id(42)).unwrap().nom.unwrap();
        banc.pas(&[(Id(42), MAT, vol_42)], &mut [(1, &mut r)]);
        let avant = r.pose(Id(42), MAT).unwrap();
        banc.diffusion.noms.suivant = SANS_NOM;
        banc.diffusion.noms.rendus = VecDeque::from([nom.place]);
        banc.casser(43, 40.0, 20.0);
        banc.avancer(&[(Id(43), MAT, vol_43)]);
        let mut fausse = banc.trames_de(1).poses;
        fausse[ENTETE + 2] = nom.generation;
        assert_eq!(r.recevoir(&fausse).unwrap().appliques, 1);
        assert_ne!(r.pose(Id(42), MAT), Some(avant));
    }

    #[test]
    fn poses_a_tour_de_role() {
        let mut banc = Banc::new();
        let mut r = Recepteur::new();
        banc.client(1, 250.0, 250.0);
        let mut vol = Vec::new();
        for i in 0..100_u32 {
            let (x, z) = (10.0 + 45.0 * f64::from(i % 10), 10.0 + 45.0 * f64::from(i / 10));
            banc.casser(u64::from(i) + 1, x, z);
            vol.push((Id(u64::from(i) + 1), MAT, pose(x, 2.0, z, 0.2)));
        }
        // Les 100 états arrivent d'abord (16 par tick).
        while r.len() < 100 {
            banc.pas(&[], &mut [(1, &mut r)]);
        }
        let mut ticks = 0;
        while (1..=100).any(|id| r.pose(Id(id), MAT).is_none()) {
            let recus = banc.pas(&vol, &mut [(1, &mut r)]);
            ticks += 1;
            assert_eq!(recus[0][1].appliques as usize, POSES_PAR_TICK);
            assert!(ticks <= 4);
        }
        assert_eq!(ticks, 100_usize.div_ceil(POSES_PAR_TICK));
    }

    #[test]
    fn reprise_depuis_la_table() {
        let mut banc = Banc::new();
        banc.casser(1, 20.0, 20.0);
        banc.casser(2, 620.0, 20.0);
        banc.table.publier();
        // La diffusion n'a pas vu ces ruptures : elle est reconstruite depuis la table.
        let mut r = Recepteur::new();
        banc.client(1, 10.0, 10.0);
        banc.pas(&[], &mut [(1, &mut r)]);
        assert!(r.is_empty());
        banc.diffusion.reprendre(&banc.table);
        banc.pas(&[], &mut [(1, &mut r)]);
        verifier_accord(&r, &banc.table, 10.0, 10.0, RAYON_RESUME);
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn scenario_d_un_lampadaire_octets_mesures() {
        let mut banc = Banc::new();
        let (mut a, mut b, mut loin) = (Recepteur::new(), Recepteur::new(), Recepteur::new());
        banc.client(1, 10.0, 10.0);
        banc.client(2, 150.0, -30.0);
        banc.client(3, 610.0, 10.0);
        banc.pas(&[], &mut [(1, &mut a), (2, &mut b), (3, &mut loin)]);
        // Rupture au tick 2, 119 pas de chute, sommeil au tick 122, puis 30 pas de calme.
        banc.casser(42, 20.0, 20.0);
        banc.pas(&[], &mut [(1, &mut a), (2, &mut b), (3, &mut loin)]);
        for k in 0..119_u32 {
            let t = f64::from(k) / 119.0;
            let vol = pose(20.0 + 3.8 * t, 3.85 - 3.7 * t, 20.0, (1.57 * t) as f32);
            banc.pas(
                &[(Id(42), MAT, vol)],
                &mut [(1, &mut a), (2, &mut b), (3, &mut loin)],
            );
        }
        banc.changer(
            42,
            EtatMorceau::Endormi(pose(23.8, 0.15, 20.0, std::f32::consts::FRAC_PI_2)),
        );
        for _ in 0..31 {
            banc.pas(&[], &mut [(1, &mut a), (2, &mut b), (3, &mut loin)]);
        }
        assert_eq!(banc.tick, 152);
        verifier_accord(&a, &banc.table, 10.0, 10.0, RAYON_RESUME);
        verifier_accord(&b, &banc.table, 150.0, -30.0, RAYON_RESUME);
        verifier_accord(&loin, &banc.table, 610.0, 10.0, RAYON_RESUME);
        assert_eq!(banc.octets[&1], banc.octets[&2]);
        assert_eq!((banc.octets[&3][1], banc.octets[&3][2]), (0, 0));
        println!(
            "scénario d'un lampadaire (152 ticks, 119 poses) : client proche {:?} octets (fiable, poses, effets), \
             total {} ; client à 600 m {:?}, total {}",
            banc.octets[&1],
            banc.octets[&1].iter().sum::<usize>(),
            banc.octets[&3],
            banc.octets[&3].iter().sum::<usize>()
        );
    }
}

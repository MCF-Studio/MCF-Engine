//! Streaming par chunk (consigne C-2026-12-15-E3, `mcf/docs/streaming-bati.md`) : quels éléments créer et retirer
//! autour de l'œil, dans quel ordre, sans parcourir toute la carte. Rust pur, sans rendu : le jeu et l'éditeur
//! branchent leur création d'entités dessus.
//!
//! - [`Index`] : éléments rangés par chunk de [`COTE_CHUNK_M`] m (centre de l'élément).
//! - [`Flux`] : ensemble voulu (distance au centre sous la portée), hystérésis d'un chunk pour le retrait, file des
//!   créations triée par distance (le plus proche d'abord). Recalcul seulement quand l'œil change de chunk ou que
//!   l'index change : coût proportionnel aux chunks du rayon, pas à la carte.
//! - Le budget par image est celui de l'hôte : il prend au plus ce qu'il peut créer ([`Flux::prochain`]).

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use mcf_geo::P2;

/// Côté d'un chunk (m) : la grille des blocs de terrain (`relief::BLOC_TERRAIN` × 4 m).
pub const COTE_CHUNK_M: f64 = 128.0;

/// Coordonnées d'un chunk.
pub type Chunk = (i32, i32);

/// Chunk du point `p` (bornes de `i32` pour une coordonnée non finie ou énorme : donnée non fiable).
pub fn chunk_de(p: P2) -> Chunk {
    let c = |v: f64| {
        let k = (v / COTE_CHUNK_M).floor();
        if k.is_finite() {
            k.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
        } else {
            0
        }
    };
    (c(p[0]), c(p[1]))
}

/// Éléments rangés par chunk.
#[derive(Debug, Clone)]
pub struct Index<K> {
    chunks: HashMap<Chunk, Vec<(K, P2)>>,
    /// Croît à chaque changement : le [`Flux`] recalcule son ensemble voulu.
    version: u64,
}

impl<K> Default for Index<K> {
    fn default() -> Self {
        Self {
            chunks: HashMap::new(),
            version: 0,
        }
    }
}

impl<K: Copy + Eq + Hash> Index<K> {
    /// Index des éléments `(clé, centre)`.
    pub fn construire(elements: impl IntoIterator<Item = (K, P2)>) -> Self {
        let mut chunks: HashMap<Chunk, Vec<(K, P2)>> = HashMap::new();
        for (k, p) in elements {
            chunks.entry(chunk_de(p)).or_default().push((k, p));
        }
        // Version unique à chaque construction : un index refait (gomme puis pose, œil immobile) n'a jamais la
        // version du précédent, sinon le flux ne recalculerait rien.
        static PROCHAINE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let version = PROCHAINE.fetch_add(1 << 32, std::sync::atomic::Ordering::Relaxed);
        Self { chunks, version }
    }

    /// Nombre d'éléments.
    pub fn len(&self) -> usize {
        self.chunks.values().map(Vec::len).sum()
    }

    /// Aucun élément.
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Retire l'élément `k` (centre `ancien`), s'il y est.
    pub fn retirer(&mut self, k: K, ancien: P2) {
        let c = chunk_de(ancien);
        if let Some(v) = self.chunks.get_mut(&c) {
            v.retain(|(x, _)| *x != k);
            if v.is_empty() {
                self.chunks.remove(&c);
            }
        }
        self.version += 1;
    }

    /// Ajoute ou déplace l'élément `k` (centre `ancien` s'il existait, nouveau centre `p`).
    pub fn placer(&mut self, k: K, ancien: Option<P2>, p: P2) {
        if let Some(a) = ancien {
            self.retirer(k, a);
        }
        self.chunks.entry(chunk_de(p)).or_default().push((k, p));
        self.version += 1;
    }

    /// Éléments des chunks à moins de `rayon` m de `centre` (boîte de chunks qui couvre le disque).
    fn autour(&self, centre: P2, rayon: f64) -> impl Iterator<Item = (K, P2)> + '_ {
        let (a, b) = (
            chunk_de([centre[0] - rayon, centre[1] - rayon]),
            chunk_de([centre[0] + rayon, centre[1] + rayon]),
        );
        let n = (i64::from(b.0) - i64::from(a.0) + 1) * (i64::from(b.1) - i64::from(a.1) + 1);
        // Peu de chunks dans le rayon : on les lit ; sinon (rayon énorme), on parcourt les chunks non vides.
        let par_boite = n <= self.chunks.len() as i64 * 4;
        let boite = par_boite.then(|| {
            (a.0..=b.0)
                .flat_map(move |x| (a.1..=b.1).map(move |z| (x, z)))
                .filter_map(|c| self.chunks.get(&c))
                .flatten()
                .copied()
        });
        let tous = (!par_boite).then(|| {
            self.chunks
                .iter()
                .filter(move |(c, _)| c.0 >= a.0 && c.0 <= b.0 && c.1 >= a.1 && c.1 <= b.1)
                .flat_map(|(_, v)| v.iter().copied())
        });
        boite.into_iter().flatten().chain(tous.into_iter().flatten())
    }
}

/// Distance lue d'un appelant : finie et positive, sinon 0.
fn borne(m: f64) -> f64 {
    if m.is_finite() { m.max(0.0) } else { 0.0 }
}

/// Streaming d'une catégorie d'éléments (bâtiments modélisés, décor…).
#[derive(Debug, Clone)]
pub struct Flux<K> {
    /// Portée de création (m, distance au centre de l'élément).
    portee: f64,
    /// Hystérésis (m) : un élément créé reste tant qu'il est à moins de `portee + marge`.
    marge: f64,
    /// Éléments créés (vivants chez l'hôte).
    vivants: HashSet<K>,
    /// Créations en attente, triées du plus loin au plus proche (le prochain est à la fin).
    file: Vec<(K, f64)>,
    /// Retraits en attente.
    retraits: Vec<K>,
    /// Chunk de l'œil et version de l'index au dernier calcul.
    dernier: Option<(Chunk, u64)>,
}

impl<K: Copy + Eq + Hash> Flux<K> {
    /// Flux de portée `portee` m, hystérésis d'un chunk ([`COTE_CHUNK_M`]).
    pub fn nouveau(portee: f64) -> Self {
        Self {
            portee: borne(portee),
            marge: COTE_CHUNK_M,
            vivants: HashSet::new(),
            file: Vec::new(),
            retraits: Vec::new(),
            dernier: None,
        }
    }

    /// Change l'hystérésis (m, ≥ 0 ; une valeur non finie donne 0). Chaque client règle la sienne (herbe : quelques
    /// mètres, bâtiments : un chunk). Prise en compte au prochain recalcul, qui n'a lieu qu'au changement de chunk de
    /// l'œil ou d'index.
    pub fn avec_marge(mut self, marge: f64) -> Self {
        self.marge = borne(marge);
        self.dernier = None;
        self
    }

    /// Recalcule l'ensemble voulu si l'œil a changé de chunk ou si l'index a changé. `oeil` : `None` = rien de
    /// voulu (œil trop haut, monde absent).
    pub fn mettre_a_jour(&mut self, index: &Index<K>, oeil: Option<P2>) {
        let cle = oeil.map(|o| (chunk_de(o), index.version));
        if cle == self.dernier && cle.is_some() {
            return;
        }
        self.dernier = cle;
        let Some(o) = oeil else {
            self.file.clear();
            self.retraits.extend(self.vivants.iter().copied());
            return;
        };
        // Hystérésis : un vivant reste tant qu'il est à moins de portée + marge.
        let garde = self.portee + self.marge;
        let mut gardes = HashSet::new();
        let mut file = Vec::new();
        for (k, p) in index.autour(o, garde) {
            let d = ((p[0] - o[0]).powi(2) + (p[1] - o[1]).powi(2)).sqrt();
            if self.vivants.contains(&k) {
                if d < garde {
                    gardes.insert(k);
                }
            } else if d < self.portee {
                file.push((k, d));
            }
        }
        self.retraits = self
            .vivants
            .iter()
            .copied()
            .filter(|k| !gardes.contains(k))
            .collect();
        file.sort_by(|a, b| b.1.total_cmp(&a.1));
        self.file = file;
    }

    /// Prochain élément à créer (le plus proche), marqué vivant. `None` : file vide.
    pub fn prochain(&mut self) -> Option<K> {
        let (k, _) = self.file.pop()?;
        self.vivants.insert(k);
        Some(k)
    }

    /// Prochain élément à retirer, marqué mort.
    pub fn prochain_retrait(&mut self) -> Option<K> {
        let k = self.retraits.pop()?;
        self.vivants.remove(&k);
        Some(k)
    }

    /// Oublie un élément (supprimé de la carte, ou créé puis refusé par l'hôte).
    pub fn oublier(&mut self, k: K) {
        self.vivants.remove(&k);
        self.file.retain(|(x, _)| *x != k);
        self.retraits.retain(|x| *x != k);
    }

    /// Repart de zéro (monde rechargé) : l'hôte a déjà retiré ses entités.
    pub fn vider(&mut self) {
        self.vivants.clear();
        self.file.clear();
        self.retraits.clear();
        self.dernier = None;
    }

    /// Éléments vivants.
    pub fn vivants(&self) -> usize {
        self.vivants.len()
    }

    /// Créations et retraits en attente.
    pub fn en_attente(&self) -> (usize, usize) {
        (self.file.len(), self.retraits.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ligne(n: u32, pas: f64) -> Index<u32> {
        Index::construire((0..n).map(|i| (i, [f64::from(i) * pas, 0.0])))
    }

    fn tout_creer(f: &mut Flux<u32>) -> Vec<u32> {
        std::iter::from_fn(|| f.prochain()).collect()
    }

    #[test]
    fn plus_proche_d_abord_et_portee() {
        let index = ligne(100, 10.0);
        let mut f = Flux::nouveau(55.0);
        f.mettre_a_jour(&index, Some([0.0, 0.0]));
        assert_eq!(tout_creer(&mut f), vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(f.vivants(), 6);
    }

    #[test]
    fn hysteresis_et_retrait() {
        let index = ligne(100, 10.0);
        let mut f = Flux::nouveau(55.0);
        f.mettre_a_jour(&index, Some([0.0, 0.0]));
        tout_creer(&mut f);
        // L'œil avance de 120 m : 0..5 (70 à 120 m) restent sous portée + 1 chunk (183 m) ; rien n'est retiré.
        f.mettre_a_jour(&index, Some([120.0, 0.0]));
        assert_eq!(f.en_attente().1, 0);
        // Loin : tout est retiré.
        f.mettre_a_jour(&index, Some([5000.0, 0.0]));
        let retires: HashSet<u32> = std::iter::from_fn(|| f.prochain_retrait()).collect();
        assert_eq!(retires, (0..6).collect());
        assert_eq!(f.vivants(), 0);
    }

    #[test]
    fn marge_reglable() {
        let index = ligne(100, 10.0);
        let mut f = Flux::nouveau(55.0).avec_marge(20.0);
        f.mettre_a_jour(&index, Some([0.0, 0.0]));
        tout_creer(&mut f);
        // L'œil avance de 130 m (chunk suivant) : garde = 75 m, 0..5 sont à 80 m et plus, donc tous retirés.
        f.mettre_a_jour(&index, Some([130.0, 0.0]));
        let retires: HashSet<u32> = std::iter::from_fn(|| f.prochain_retrait()).collect();
        assert_eq!(retires, (0..6).collect());
        let f = Flux::<u32>::nouveau(10.0).avec_marge(f64::NAN);
        assert_eq!(f.marge, 0.0);
    }

    #[test]
    fn pas_de_recalcul_dans_le_meme_chunk_mais_apres_un_changement_d_index() {
        let mut index = ligne(10, 10.0);
        let mut f = Flux::nouveau(1000.0);
        f.mettre_a_jour(&index, Some([1.0, 1.0]));
        tout_creer(&mut f);
        f.mettre_a_jour(&index, Some([2.0, 2.0]));
        assert_eq!(f.en_attente(), (0, 0));
        index.placer(42, None, [5.0, 5.0]);
        f.mettre_a_jour(&index, Some([2.0, 2.0]));
        assert_eq!(tout_creer(&mut f), vec![42]);
        index.retirer(42, [5.0, 5.0]);
        f.mettre_a_jour(&index, Some([2.0, 2.0]));
        assert_eq!(f.prochain_retrait(), Some(42));
    }

    #[test]
    fn sans_oeil_tout_part_et_donnees_folles_bornees() {
        let index = Index::construire([(1u32, [f64::NAN, 1e300]), (2, [0.0, 0.0])]);
        assert_eq!(index.len(), 2);
        let mut f = Flux::nouveau(f64::INFINITY);
        f.mettre_a_jour(&index, Some([0.0, 0.0]));
        assert!(tout_creer(&mut f).is_empty(), "portée non finie = 0");
        let mut f = Flux::nouveau(10.0);
        f.mettre_a_jour(&index, Some([0.0, 0.0]));
        assert_eq!(tout_creer(&mut f), vec![2]);
        f.mettre_a_jour(&index, None);
        assert_eq!(f.prochain_retrait(), Some(2));
    }

    #[test]
    fn rayon_enorme_ne_parcourt_que_les_chunks_non_vides() {
        let index = ligne(3, 1000.0);
        let mut f = Flux::nouveau(1e9);
        f.mettre_a_jour(&index, Some([0.0, 0.0]));
        assert_eq!(tout_creer(&mut f), vec![0, 1, 2]);
    }
}

//! **Pertinence par client** (interest management) : chaque client reçoit seulement les entités de son
//! voisinage, et les entités lointaines moins souvent.
//!
//! Principe :
//! - une **grille spatiale** (plan XZ, cellules carrées de taille réglable) range chaque entité qui porte un
//!   [`PointPertinence`] ;
//! - chaque lien client qui porte un [`ObservateurPertinence`] regarde depuis la position d'une entité (son
//!   avatar, en général) ;
//! - des **paliers** de distance donnent une période d'envoi : 1 = chaque tick, 3 = un tick sur trois, etc.
//!   Au-delà du dernier palier, l'entité est **cachée** au client (supprimée chez lui) ;
//! - la période passe par la priorité de replicon (`PriorityMap` du lien, priorité 1/période) : entre deux
//!   envois, l'entité reste chez le client avec son dernier état ; pas de disparition, pas de réapparition.
//!
//! Le calcul (grille, paliers, différences) est pur et testé sans réseau ; le plugin applique les
//! différences avec [`VisibilityExt`] juste avant l'envoi de la réplication.
//!
//! Sécurité : une entité gérée est cachée par défaut à un client observateur, dès sa création ; elle lui
//! est montrée seulement si elle entre dans son rayon. Un lien **sans** [`ObservateurPertinence`] n'est
//! pas filtré (il reçoit tout) : le jeu doit en poser un sur chaque lien de joueur.
//!
//! Limites (P0) : distance 2D (la hauteur est ignorée : un immeuble à étages compte comme un seul point) ;
//! pas d'occlusion ; la période réduite n'est pas compensée côté client (pas d'interpolation en P0).

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::tasks::{ComputeTaskPool, ParallelSliceMut, TaskPool};
use lightyear::prelude::{PriorityMap, ReplicationSystems, VisibilityExt};

/// Un palier de distance : jusqu'à `rayon` (m, plan XZ), l'entité est envoyée un tick sur `periode`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palier {
    /// Distance maximale du palier (m, plan XZ).
    pub rayon: f32,
    /// Un envoi tous les `periode` ticks (1 = chaque tick).
    pub periode: u32,
}

/// Réglages de la pertinence. Les paliers sont triés par rayon croissant ; au-delà du dernier, l'entité
/// est cachée.
#[derive(Resource, Clone, Debug)]
pub struct ReglagesPertinence {
    /// Côté d'une cellule de la grille (m). De l'ordre du plus petit rayon : assez de cellules pour trier,
    /// pas trop pour parcourir.
    pub taille_cellule: f32,
    /// Paliers de distance, par rayon croissant.
    pub paliers: Vec<Palier>,
    /// Le voisinage est recalculé un tick sur `intervalle` (1 = chaque tick). Entre deux calculs, une
    /// entité **nouvelle** est quand même cachée tout de suite aux observateurs ; elle apparaît au
    /// calcul suivant si elle est à portée.
    pub intervalle: u32,
}

impl Default for ReglagesPertinence {
    /// Plein débit jusqu'à 32 m, 1/3 jusqu'à 96 m, 1/6 jusqu'à 250 m, caché au-delà ; voisinage
    /// recalculé un tick sur 3 (100 ms à 30 Hz).
    fn default() -> Self {
        Self {
            taille_cellule: 64.0,
            intervalle: 3,
            paliers: vec![
                Palier {
                    rayon: 32.0,
                    periode: 1,
                },
                Palier {
                    rayon: 96.0,
                    periode: 3,
                },
                Palier {
                    rayon: 250.0,
                    periode: 6,
                },
            ],
        }
    }
}

impl ReglagesPertinence {
    /// Rayon de visibilité maximal (dernier palier).
    pub fn rayon_max(&self) -> f32 {
        self.paliers.last().map_or(0.0, |p| p.rayon)
    }

    /// Période d'envoi à la distance² `d2`, ou `None` si l'entité est hors de portée.
    pub fn periode(&self, d2: f32) -> Option<u32> {
        self.paliers
            .iter()
            .find(|p| d2 <= p.rayon * p.rayon)
            .map(|p| p.periode.max(1))
    }

    /// Contrôle des réglages : taille et rayons finis et positifs, rayons croissants.
    pub fn valider(&self) -> Result<(), String> {
        if !(1..=60).contains(&self.intervalle) {
            return Err(format!("intervalle : 1 à 60 ticks (reçu {})", self.intervalle));
        }
        if !(self.taille_cellule.is_finite() && self.taille_cellule > 0.0) {
            return Err(format!("taille de cellule invalide : {}", self.taille_cellule));
        }
        let mut avant = 0.0;
        for p in &self.paliers {
            if !(p.rayon.is_finite() && p.rayon > avant) {
                return Err(format!(
                    "rayons attendus positifs et croissants : {:?}",
                    self.paliers
                ));
            }
            avant = p.rayon;
        }
        // Borne du parcours : (2 × rayon / cellule + 1)² cellules par observateur et par tick.
        if self.rayon_max() / self.taille_cellule > 32.0 {
            return Err(format!(
                "cellule trop petite pour le rayon : {} m pour {} m (32 cellules de rayon au plus)",
                self.taille_cellule,
                self.rayon_max()
            ));
        }
        Ok(())
    }
}

/// Position d'une entité gérée par la pertinence (m, repère du moteur : Y en haut). Le jeu la tient à
/// jour (copie de sa position).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct PointPertinence(pub Vec3);

/// À poser sur un **lien client** : le client regarde depuis la position (le [`PointPertinence`]) de
/// cette entité.
#[derive(Component, Clone, Copy, Debug)]
pub struct ObservateurPertinence(pub Entity);

/// Changement à appliquer pour un client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changement {
    /// Entre dans la portée, avec sa période d'envoi.
    Montrer(Entity, u32),
    /// Reste à portée, change de palier.
    Periode(Entity, u32),
    /// Sort de la portée : supprimée chez le client.
    Cacher(Entity),
}

/// Grille spatiale du plan XZ, reconstruite à chaque tick.
#[derive(Default)]
pub struct GrilleSpatiale {
    taille: f32,
    cellules: HashMap<(i32, i32), Vec<(Entity, Vec2)>>,
}

impl GrilleSpatiale {
    fn cellule(&self, x: f32) -> i32 {
        // Coordonnée hors de i32 (position absurde) : saturée, l'entité reste dans une cellule.
        (x / self.taille).floor() as i32
    }

    /// Réutilise les cellules occupées et oublie celles que les joueurs ont quittées.
    pub fn remplir(&mut self, taille: f32, points: impl IntoIterator<Item = (Entity, Vec3)>) {
        self.taille = taille;
        for v in self.cellules.values_mut() {
            v.clear();
        }
        for (e, p) in points {
            if !p.is_finite() {
                continue;
            }
            let q = Vec2::new(p.x, p.z);
            let c = (self.cellule(q.x), self.cellule(q.y));
            self.cellules.entry(c).or_default().push((e, q));
        }
        // Sans éviction, le travail de chaque tick grandit avec toute la carte déjà parcourue.
        self.cellules.retain(|_, points| !points.is_empty());
    }

    /// Appelle `f(entité, distance²)` pour chaque entité à `rayon` ou moins de `centre` (plan XZ). Le
    /// test exact de distance suit le tri par cellule : une entité juste de l'autre côté d'un bord de
    /// cellule est trouvée.
    pub fn voisins(&self, centre: Vec3, rayon: f32, mut f: impl FnMut(Entity, f32)) {
        if !centre.is_finite()
            || !rayon.is_finite()
            || rayon < 0.0
            || !self.taille.is_finite()
            || self.taille <= 0.0
        {
            return;
        }
        let c = Vec2::new(centre.x, centre.z);
        let r2 = rayon * rayon;
        let (x0, x1) = (self.cellule(c.x - rayon), self.cellule(c.x + rayon));
        let (z0, z1) = (self.cellule(c.y - rayon), self.cellule(c.y + rayon));
        // Une portée démesurée ou une très petite maille ne doit jamais provoquer
        // des milliards de recherches de cellules vides (même après saturation en i32).
        let visites = (u64::from(x0.abs_diff(x1)) + 1).saturating_mul(u64::from(z0.abs_diff(z1)) + 1);
        let mut visiter = |v: &[(Entity, Vec2)]| {
            for (e, q) in v {
                let d2 = c.distance_squared(*q);
                if d2 <= r2 {
                    f(*e, d2);
                }
            }
        };
        if visites > (self.cellules.len() as u64).saturating_mul(4) {
            for (&(x, z), v) in &self.cellules {
                if (x0..=x1).contains(&x) && (z0..=z1).contains(&z) {
                    visiter(v);
                }
            }
            return;
        }
        for cx in x0..=x1 {
            for cz in z0..=z1 {
                let Some(v) = self.cellules.get(&(cx, cz)) else {
                    continue;
                };
                visiter(v);
            }
        }
    }
}

/// Vue d'un observateur placé en `centre` : entités à portée et leur période d'envoi.
pub fn calculer_vue(
    grille: &GrilleSpatiale,
    reglages: &ReglagesPertinence,
    centre: Vec3,
    vue: &mut HashMap<Entity, u32>,
) {
    vue.clear();
    grille.voisins(centre, reglages.rayon_max(), |e, d2| {
        if let Some(periode) = reglages.periode(d2) {
            vue.insert(e, periode);
        }
    });
}

/// Changements pour passer de la vue `avant` à la vue `apres`. Une entité absente d'une vue est cachée.
pub fn differences(avant: &HashMap<Entity, u32>, apres: &HashMap<Entity, u32>, sortie: &mut Vec<Changement>) {
    for (e, p) in apres {
        match avant.get(e) {
            None => sortie.push(Changement::Montrer(*e, *p)),
            Some(q) if q != p => sortie.push(Changement::Periode(*e, *p)),
            Some(_) => {}
        }
    }
    for e in avant.keys() {
        if !apres.contains_key(e) {
            sortie.push(Changement::Cacher(*e));
        }
    }
}

/// Vue courante d'un lien observateur (posée par le plugin).
#[derive(Component, Default)]
pub struct EtatPertinence {
    vue: HashMap<Entity, u32>,
}

impl EtatPertinence {
    /// Nombre d'entités envoyées à ce client.
    pub fn presentes(&self) -> usize {
        self.vue.len()
    }
}

/// Compteurs du dernier tick (diagnostic et bancs).
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct StatsPertinence {
    /// Ticks de pertinence depuis le démarrage.
    pub ticks: u64,
    /// Liens observateurs traités au dernier tick.
    pub observateurs: usize,
    /// Paires (client, entité) à portée.
    pub paires: usize,
    /// Paires à portée et à plein débit (période 1).
    pub paires_plein_debit: usize,
    /// Changements de visibilité ou de période appliqués.
    pub changements: usize,
}

/// Plugin serveur : applique la pertinence avant chaque envoi de réplication.
pub struct PertinencePlugin(pub ReglagesPertinence);

impl Plugin for PertinencePlugin {
    fn build(&self, app: &mut App) {
        if let Err(e) = self.0.valider() {
            panic!("PertinencePlugin : {e}");
        }
        app.insert_resource(self.0.clone())
            .init_resource::<StatsPertinence>()
            .add_systems(PostUpdate, appliquer_pertinence.before(ReplicationSystems::Send));
    }
}

#[derive(Default)]
struct Tampons {
    grille: GrilleSpatiale,
    points: Vec<(Entity, Vec3)>,
    nouveaux: Vec<Entity>,
    vues: Vec<VueCalculee>,
}

#[derive(Default)]
struct VueCalculee {
    vue: HashMap<Entity, u32>,
    changements: Vec<Changement>,
    plein_debit: usize,
}

// Les tâches ne lisent que la grille et l'état précédent. Les mutations de visibilité
// de Lightyear restent ordonnées sur le fil qui possède le monde.
fn preparer_vues(
    monde: &World,
    grille: &GrilleSpatiale,
    reglages: &ReglagesPertinence,
    liens: &[(Entity, Entity)],
    vues: &mut Vec<VueCalculee>,
    pool: Option<&TaskPool>,
) {
    vues.resize_with(liens.len(), VueCalculee::default);
    let calculer = |i: usize, resultat: &mut VueCalculee| {
        let (lien, point) = liens[i];
        match monde.get::<PointPertinence>(point) {
            Some(c) => calculer_vue(grille, reglages, c.0, &mut resultat.vue),
            None => resultat.vue.clear(),
        }
        resultat.changements.clear();
        let vide = EtatPertinence::default();
        let avant = monde.get::<EtatPertinence>(lien).unwrap_or(&vide);
        differences(&avant.vue, &resultat.vue, &mut resultat.changements);
        resultat.plein_debit = resultat.vue.values().filter(|p| **p == 1).count();
    };
    if let Some(pool) = pool.filter(|p| p.thread_num() > 1 && liens.len() >= 64) {
        let taille = liens.len().div_ceil(pool.thread_num()).max(16);
        vues.par_chunk_map_mut(pool, taille, |lot, tranche| {
            for (i, resultat) in tranche.iter_mut().enumerate() {
                calculer(lot * taille + i, resultat);
            }
        });
    } else {
        for (i, resultat) in vues.iter_mut().enumerate() {
            calculer(i, resultat);
        }
    }
}

/// Visibilité (filtre manuel de lightyear) et période d'envoi (`PriorityMap` de replicon : priorité
/// 1/période, les mutations d'une entité partent au plus un tick sur `période`).
fn appliquer_pertinence(
    world: &mut World,
    nouveaux_q: &mut QueryState<Entity, Added<PointPertinence>>,
    points_q: &mut QueryState<(Entity, &PointPertinence)>,
    // `PriorityMap` est requis par `AuthorizedClient`, comme la visibilité par client de replicon : un
    // lien qui le porte peut être filtré.
    liens_q: &mut QueryState<(Entity, &ObservateurPertinence), With<PriorityMap>>,
    mut tampons: Local<Tampons>,
) {
    let reglages = world.resource::<ReglagesPertinence>().clone();
    let tick = world.resource::<StatsPertinence>().ticks;
    let t = &mut *tampons;

    t.nouveaux.clear();
    t.nouveaux.extend(nouveaux_q.iter(world));
    let mut liens: Vec<(Entity, Entity)> = liens_q.iter(world).map(|(l, o)| (l, o.0)).collect();
    let calcul = tick.is_multiple_of(u64::from(reglages.intervalle.max(1)));
    // La grille sert aux ticks de calcul et aux observateurs nouveaux (vue initiale tout de suite).
    if calcul
        || liens
            .iter()
            .any(|(l, _)| world.get::<EtatPertinence>(*l).is_none())
    {
        t.points.clear();
        t.points.extend(points_q.iter(world).map(|(e, p)| (e, p.0)));
        t.grille
            .remplir(reglages.taille_cellule, t.points.iter().copied());
    }
    let precedentes = *world.resource::<StatsPertinence>();
    let mut stats = StatsPertinence {
        ticks: tick + 1,
        ..default()
    };
    if !calcul {
        // Aucun calcul hors échéance, sauf à l'arrivée d'un observateur.
        liens.retain(|&(lien, _)| {
            if world.get::<EtatPertinence>(lien).is_none() {
                return true;
            }
            for &e in &t.nouveaux {
                world.lose_visibility(e, lien);
            }
            false
        });
    }
    if !liens.is_empty() || calcul {
        preparer_vues(
            world,
            &t.grille,
            &reglages,
            &liens,
            &mut t.vues,
            ComputeTaskPool::try_get().map(|p| &**p),
        );
    }
    for ((lien, _), resultat) in liens.into_iter().zip(&mut t.vues) {
        let premier = world.get::<EtatPertinence>(lien).is_none();
        // Nouvel observateur : tout ce qui existe lui est caché. Entité nouvelle : cachée à tous. Le
        // calcul ci-dessous montre ensuite ce qui est à portée (avant l'envoi de ce tick).
        if premier {
            for &(e, _) in &t.points {
                world.lose_visibility(e, lien);
            }
        } else {
            for &e in &t.nouveaux {
                world.lose_visibility(e, lien);
            }
        }
        for ch in &resultat.changements {
            match *ch {
                Changement::Montrer(e, p) => {
                    world.gain_visibility(e, lien);
                    regler_priorite(world, lien, e, Some(p));
                }
                Changement::Periode(e, p) => regler_priorite(world, lien, e, Some(p)),
                Changement::Cacher(e) => {
                    // Entité détruite : replicon envoie déjà sa suppression.
                    if world.get_entity(e).is_ok() {
                        world.lose_visibility(e, lien);
                    }
                    regler_priorite(world, lien, e, None);
                }
            }
        }
        stats.observateurs += 1;
        stats.changements += resultat.changements.len();
        stats.paires += resultat.vue.len();
        stats.paires_plein_debit += resultat.plein_debit;
        if let Some(mut etat) = world.get_mut::<EtatPertinence>(lien) {
            std::mem::swap(&mut etat.vue, &mut resultat.vue);
        } else {
            world.entity_mut(lien).insert(EtatPertinence {
                vue: std::mem::take(&mut resultat.vue),
            });
        }
    }
    if !calcul {
        // Les compteurs décrivent le dernier calcul.
        stats = StatsPertinence {
            ticks: tick + 1,
            ..precedentes
        };
    }
    *world.resource_mut::<StatsPertinence>() = stats;
}

fn regler_priorite(world: &mut World, lien: Entity, e: Entity, periode: Option<u32>) {
    let Some(mut carte) = world.get_mut::<PriorityMap>(lien) else {
        return;
    };
    match periode {
        Some(p) if p > 1 => {
            carte.insert(e, 1.0 / p as f32);
        }
        _ => {
            carte.remove(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(i: u32) -> Entity {
        Entity::from_raw_u32(i).expect("indice valide")
    }

    fn reglages() -> ReglagesPertinence {
        ReglagesPertinence {
            taille_cellule: 10.0,
            intervalle: 1,
            paliers: vec![
                Palier {
                    rayon: 10.0,
                    periode: 1,
                },
                Palier {
                    rayon: 30.0,
                    periode: 3,
                },
            ],
        }
    }

    fn grille(points: &[(u32, Vec3)]) -> GrilleSpatiale {
        let mut g = GrilleSpatiale::default();
        g.remplir(10.0, points.iter().map(|(i, p)| (e(*i), *p)));
        g
    }

    fn vue(g: &GrilleSpatiale, centre: Vec3) -> HashMap<Entity, u32> {
        let mut v = HashMap::new();
        calculer_vue(g, &reglages(), centre, &mut v);
        v
    }

    fn diff(avant: &HashMap<Entity, u32>, apres: &HashMap<Entity, u32>) -> Vec<Changement> {
        let mut ch = Vec::new();
        differences(avant, apres, &mut ch);
        ch.sort_by_key(|c| format!("{c:?}"));
        ch
    }

    #[test]
    fn paliers_et_reglages() {
        let r = reglages();
        assert_eq!(r.periode(0.0), Some(1));
        assert_eq!(r.periode(100.0), Some(1)); // exactement 10 m : inclus
        assert_eq!(r.periode(100.1), Some(3));
        assert_eq!(r.periode(900.0), Some(3));
        assert_eq!(r.periode(900.1), None);
        assert!(r.valider().is_ok());
        assert!(ReglagesPertinence::default().valider().is_ok());
        let mut mauvais = r.clone();
        mauvais.paliers.reverse();
        assert!(mauvais.valider().is_err());
        let mut mauvais = r.clone();
        mauvais.taille_cellule = f32::NAN;
        assert!(mauvais.valider().is_err());
        let mut mauvais = r.clone();
        mauvais.intervalle = 0;
        assert!(mauvais.valider().is_err());
        let mut mauvais = r;
        mauvais.taille_cellule = 0.5; // 60 cellules de rayon : parcours trop long
        assert!(mauvais.valider().is_err());
    }

    #[test]
    fn entree_et_sortie_de_zone() {
        let loin = grille(&[(1, Vec3::new(50.0, 0.0, 0.0))]);
        let moyen = grille(&[(1, Vec3::new(20.0, 0.0, 0.0))]);
        let pres = grille(&[(1, Vec3::new(5.0, 0.0, 0.0))]);
        let (v0, v1, v2, v3) = (
            vue(&loin, Vec3::ZERO),
            vue(&moyen, Vec3::ZERO),
            vue(&pres, Vec3::ZERO),
            vue(&loin, Vec3::ZERO),
        );
        assert!(v0.is_empty());
        assert_eq!(diff(&v0, &v1), vec![Changement::Montrer(e(1), 3)]);
        assert_eq!(diff(&v1, &v2), vec![Changement::Periode(e(1), 1)]);
        assert_eq!(diff(&v2, &v2), vec![]);
        assert_eq!(diff(&v2, &v3), vec![Changement::Cacher(e(1))]);
    }

    #[test]
    fn teleport_de_l_observateur() {
        let g = grille(&[
            (1, Vec3::new(2.0, 0.0, 0.0)),
            (2, Vec3::new(3.0, 0.0, 1.0)),
            (3, Vec3::new(1000.0, 0.0, 1000.0)),
        ]);
        let avant = vue(&g, Vec3::ZERO);
        let apres = vue(&g, Vec3::new(1001.0, 0.0, 1000.0));
        assert_eq!(avant.len(), 2);
        assert_eq!(
            diff(&avant, &apres),
            vec![
                Changement::Cacher(e(1)),
                Changement::Cacher(e(2)),
                Changement::Montrer(e(3), 1)
            ]
        );
    }

    #[test]
    fn teleport_d_une_entite() {
        let ici = vue(&grille(&[(7, Vec3::new(1.0, 0.0, 1.0))]), Vec3::ZERO);
        let ailleurs = vue(&grille(&[(7, Vec3::new(-5000.0, 0.0, 3000.0))]), Vec3::ZERO);
        assert_eq!(diff(&ici, &ailleurs), vec![Changement::Cacher(e(7))]);
        assert_eq!(diff(&ailleurs, &ici), vec![Changement::Montrer(e(7), 1)]);
    }

    #[test]
    fn memes_vues_sur_un_et_plusieurs_fils() {
        let mut monde = World::new();
        let mut grille = GrilleSpatiale::default();
        let mut points = Vec::new();
        let mut liens = Vec::new();
        for i in 0..256 {
            let position = Vec3::new((i % 16) as f32 * 4.0, 0.0, (i / 16) as f32 * 4.0);
            let point = monde.spawn(PointPertinence(position)).id();
            points.push((point, position));
            let lien = monde
                .spawn(EtatPertinence {
                    vue: HashMap::from([(point, 3)]),
                })
                .id();
            liens.push((lien, point));
        }
        grille.remplir(10.0, points);
        let pool = bevy::tasks::TaskPoolBuilder::new().num_threads(3).build();
        let (mut reference, mut essai) = (Vec::new(), Vec::new());
        for n in [256, 200, 65, 1, 0] {
            for (cible, fils) in [(&mut reference, None), (&mut essai, Some(&pool))] {
                preparer_vues(&monde, &grille, &reglages(), &liens[..n], cible, fils);
            }
            if n >= 200 && std::env::var_os("MCF_MESURER_VUES").is_some() {
                let r = reglages();
                for (cible, fils) in [(&mut reference, None), (&mut essai, Some(&pool))] {
                    let debut = std::time::Instant::now();
                    for _ in 0..50 {
                        preparer_vues(&monde, &grille, &r, &liens[..n], cible, fils);
                        std::hint::black_box(&*cible);
                    }
                    println!(
                        "{n} vues, {} fil(s), {:.3} ms/calcul",
                        fils.map_or(1, TaskPool::thread_num),
                        debut.elapsed().as_secs_f64() * 20.
                    );
                }
            }
            assert_eq!(essai.len(), n);
            for (a, b) in reference.iter().zip(&essai) {
                assert_eq!(a.vue, b.vue);
                assert_eq!(a.plein_debit, b.plein_debit);
                assert_eq!(a.changements.len(), b.changements.len());
                assert!(a.changements.iter().all(|c| b.changements.contains(c)));
            }
        }
    }

    #[test]
    fn trajet_et_portee_extreme_restent_bornes() {
        let mut g = GrilleSpatiale::default();
        for i in 0..1000 {
            g.remplir(1.0, [(e(1), Vec3::X * i as f32), (e(2), Vec3::ZERO)]);
            assert!(g.cellules.len() <= 2);
        }
        let mut vus = Vec::new();
        g.voisins(Vec3::ZERO, 1.0e10, |e, _| vus.push(e));
        assert_eq!(vus.len(), 2);
        g.voisins(Vec3::ZERO, f32::INFINITY, |_, _| panic!("portée infinie"));
        g.remplir(1.0, []);
        assert!(g.cellules.is_empty());
    }

    #[test]
    fn bord_de_cellule() {
        // Observateur à x = 9,9 m (cellule 0) ; entités dans les cellules voisines, de part et d'autre des
        // bords à 0 et 10 m, y compris en coordonnées négatives.
        let g = grille(&[
            (1, Vec3::new(10.0, 0.0, 0.0)),   // cellule 1, à 0,1 m
            (2, Vec3::new(-0.1, 0.0, 0.0)),   // cellule -1, à 10 m : palier plein (inclus)
            (3, Vec3::new(9.9, 0.0, -29.9)),  // cellule z = -3, à 29,9 m : palier réduit
            (4, Vec3::new(9.9, 0.0, -30.11)), // à 30,11 m : hors de portée
            (5, Vec3::new(39.89, 0.0, 0.0)),  // cellule 3, à 29,99 m
            (6, Vec3::new(-20.11, 0.0, 0.0)), // cellule -3, à 30,01 m : hors de portée
        ]);
        let v = vue(&g, Vec3::new(9.9, 0.0, 0.0));
        assert_eq!(v.get(&e(1)), Some(&1));
        assert_eq!(v.get(&e(2)), Some(&1));
        assert_eq!(v.get(&e(3)), Some(&3));
        assert_eq!(v.get(&e(4)), None);
        assert_eq!(v.get(&e(5)), Some(&3));
        assert_eq!(v.get(&e(6)), None);
    }

    #[test]
    fn hauteur_ignoree_et_positions_absurdes() {
        let g = grille(&[
            (1, Vec3::new(0.0, 500.0, 0.0)),
            (2, Vec3::new(f32::NAN, 0.0, 0.0)),
            (3, Vec3::new(f32::INFINITY, 0.0, 0.0)),
            (4, Vec3::new(3.0e38, 0.0, -3.0e38)),
        ]);
        let v = vue(&g, Vec3::ZERO);
        assert_eq!(v.len(), 1);
        assert!(v.contains_key(&e(1)));
        assert!(vue(&g, Vec3::NAN).is_empty());
        // Observateur à une position extrême : aucune panique, il voit l'entité 4 seulement.
        assert_eq!(vue(&g, Vec3::new(3.0e38, 0.0, -3.0e38)).len(), 1);
    }
}

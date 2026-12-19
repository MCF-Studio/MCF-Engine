//! Ce que touchent les roues et la caisse : un trait [`Sol`] (lancer de rayon pour le terrain, plans du décor
//! solide contre une boîte), un plan, une fonction de hauteur, un exemple de décor en boîtes ([`SolAvecBoites`]).
//! Spec des collisions : `mcf/docs/vehicule-collisions.md`.

use bevy::math::{Mat3, Quat, Vec3};

/// Point touché par un lancer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    /// Distance depuis l'origine du lancer (m).
    pub distance: f32,
    /// Point touché (monde).
    pub point: Vec3,
    /// Normale du sol au point touché (unitaire, vers le haut du sol).
    pub normale: Vec3,
    /// Adhérence relative du sol (1 = sec de référence ; mouillé, terre, herbe : moins).
    pub adherence: f32,
}

/// Boîte orientée (monde) : caisse d'un véhicule, obstacle du décor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Boite {
    /// Centre (monde).
    pub centre: Vec3,
    /// Orientation.
    pub rotation: Quat,
    /// Demi-tailles (m), dans le repère de la boîte.
    pub demi: Vec3,
}

/// Plan d'un obstacle du décor près d'une boîte : la boîte doit rester du côté de `normale`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanDecor {
    /// Point du plan, sur la surface de l'obstacle (monde).
    pub point: Vec3,
    /// Normale unitaire, de l'obstacle vers la boîte.
    pub normale: Vec3,
    /// Adhérence relative (1 = béton sec).
    pub adherence: f32,
    /// Identifiant stable de l'obstacle (élément, puis triangle) : ordre des contacts, sons.
    pub id: u64,
}

/// Sol interrogé par la physique des véhicules.
pub trait Sol {
    /// Premier point du sol le long du rayon `origine + t · direction` (direction unitaire), pour `t` dans
    /// `[0, longueur]`. Terrain et sol roulable : roues et coins de la caisse.
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact>;

    /// Ajoute à `sortie` les plans des obstacles **solides** du décor (bâtiments, murs, poteaux, maillages
    /// `-col`) qui touchent `boite`, déjà gonflée par le moteur : ne pas la gonfler encore. Pas le terrain : il
    /// reste à [`Sol::lancer`]. Même décor + même boîte = même liste dans le même ordre (tri par `id`) ; au plus
    /// 16 plans, les plus enfoncés. Boîte du décor : [`plan_boite_contre_boite`]. Par défaut : aucun obstacle.
    fn plans_contre_boite(&self, boite: &Boite, sortie: &mut Vec<PlanDecor>) {
        let _ = (boite, sortie);
    }

    /// Impulsion normale (N·s) que l'obstacle `id` ([`PlanDecor::id`]) peut rendre à un véhicule pendant un pas
    /// fixe avant de céder : décor cassable (`mcf/docs/destruction.md`, § 4.2). Le moteur borne à cette valeur la
    /// somme des impulsions normales de l'obstacle sur le pas fixe, par véhicule. Au-delà, l'obstacle ne pousse
    /// plus ce véhicule jusqu'à la fin du pas : le véhicule perd « maximum / masse » au plus et ne s'arrête pas
    /// net. Le choc est alors donné dans `Vehicule::decor_cede`, avec une impulsion au moins égale au maximum :
    /// c'est le signal de rupture. L'appelant retire l'obstacle avant le pas suivant. Un obstacle à maximum fini
    /// touché sans céder donne son choc dans `Vehicule::decor_touche`.
    ///
    /// Lue une fois par pas fixe et par plan. Par défaut : infinie (obstacle fixe, calcul inchangé). Pas un
    /// nombre : obstacle fixe. Nulle ou négative : l'obstacle ne retient rien, son plan est retiré.
    fn impulsion_max_ns(&self, id: u64) -> f32 {
        let _ = id;
        f32::INFINITY
    }

    /// Même valeur que [`Sol::impulsion_max_ns`], pour le véhicule `vehicule` (`EntreeVehicule::id` ; 0 pour
    /// `Vehicule::avancer`). Le moteur lit cette méthode, une fois par pas fixe, par véhicule et par plan. Un
    /// décor qui suit un choc sur plusieurs pas fixes (épisode de choc par paire véhicule-obstacle,
    /// `mcf/docs/destruction.md`, § 4.2) rend ici ce qui reste du maximum de l'obstacle pour ce véhicule.
    /// Par défaut : [`Sol::impulsion_max_ns`], la même valeur pour tous les véhicules.
    fn impulsion_max_vehicule_ns(&self, id: u64, vehicule: u64) -> f32 {
        let _ = vehicule;
        self.impulsion_max_ns(id)
    }
}

impl Boite {
    /// Axes de la boîte (monde), unitaires.
    pub fn axes(&self) -> [Vec3; 3] {
        let m = Mat3::from_quat(self.rotation);
        [m.x_axis, m.y_axis, m.z_axis]
    }

    /// Demi-épaisseur de la boîte le long de l'axe unitaire `axe`.
    pub fn rayon_sur(&self, axe: Vec3) -> f32 {
        let [a, b, c] = self.axes();
        self.demi.x * a.dot(axe).abs() + self.demi.y * b.dot(axe).abs() + self.demi.z * c.dot(axe).abs()
    }

    /// Les 8 coins (monde), dans un ordre fixe.
    pub fn coins(&self) -> [Vec3; 8] {
        let [a, b, c] = self.axes();
        let (a, b, c) = (a * self.demi.x, b * self.demi.y, c * self.demi.z);
        let mut sortie = [Vec3::ZERO; 8];
        for (i, coin) in sortie.iter_mut().enumerate() {
            let s = |bit: usize| if i & bit == 0 { -1.0 } else { 1.0 };
            *coin = self.centre + a * s(1) + b * s(2) + c * s(4);
        }
        sortie
    }
}

/// Plan de séparation entre une boîte d'obstacle et `boite` (axes séparateurs : 3 + 3 faces, 9 arêtes) : l'axe
/// de pénétration la plus faible, normale tournée de l'obstacle vers `boite`, point sur la face de l'obstacle.
/// `None` si les boîtes ne se touchent pas. Sert à l'exemple [`SolAvecBoites`] et aux boîtes du décor du jeu.
pub fn plan_boite_contre_boite(
    obstacle: &Boite,
    boite: &Boite,
    adherence: f32,
    id: u64,
) -> Option<PlanDecor> {
    let ecart = boite.centre - obstacle.centre;
    let a = obstacle.axes();
    let b = boite.axes();
    let mut meilleur: Option<(f32, Vec3)> = None;
    let mut essayer = |axe: Vec3| -> bool {
        let n2 = axe.length_squared();
        if n2 < 1e-6 {
            return true; // arêtes parallèles : axe déjà couvert par une face
        }
        let axe = axe / bevy::math::ops::sqrt(n2);
        let recouvrement = obstacle.rayon_sur(axe) + boite.rayon_sur(axe) - ecart.dot(axe).abs();
        if recouvrement < 0.0 {
            return false;
        }
        if meilleur.is_none_or(|(r, _)| recouvrement < r) {
            meilleur = Some((recouvrement, axe));
        }
        true
    };
    for axe in a.iter().chain(b.iter()) {
        if !essayer(*axe) {
            return None;
        }
    }
    for x in a {
        for y in b {
            if !essayer(x.cross(y)) {
                return None;
            }
        }
    }
    let (_, axe) = meilleur?;
    let normale = if ecart.dot(axe) < 0.0 { -axe } else { axe };
    Some(PlanDecor {
        point: obstacle.centre + normale * obstacle.rayon_sur(normale),
        normale,
        adherence,
        id,
    })
}

/// Exemple de décor : un sol plan (terrain) et des boîtes solides (murs, poteaux). Sert aux tests, aux démos, et de
/// modèle pour `plans_contre_boite` côté jeu.
#[derive(Debug, Clone)]
pub struct SolAvecBoites {
    /// Terrain.
    pub sol: SolPlan,
    /// Obstacles solides ; l'identifiant d'un plan est l'indice de la boîte.
    pub boites: Vec<Boite>,
    /// Adhérence des obstacles.
    pub adherence: f32,
}

impl Default for SolAvecBoites {
    fn default() -> Self {
        Self {
            sol: SolPlan::default(),
            boites: Vec::new(),
            adherence: 1.0,
        }
    }
}

impl Sol for SolAvecBoites {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        self.sol.lancer(origine, direction, longueur)
    }

    fn plans_contre_boite(&self, boite: &Boite, sortie: &mut Vec<PlanDecor>) {
        for (i, obstacle) in self.boites.iter().enumerate() {
            if let Some(p) = plan_boite_contre_boite(obstacle, boite, self.adherence, i as u64) {
                sortie.push(p);
            }
        }
    }
}

/// Sol plan horizontal.
#[derive(Debug, Clone, Copy)]
pub struct SolPlan {
    /// Hauteur du plan (m).
    pub hauteur: f32,
    /// Adhérence relative.
    pub adherence: f32,
}

impl Default for SolPlan {
    fn default() -> Self {
        Self {
            hauteur: 0.0,
            adherence: 1.0,
        }
    }
}

impl Sol for SolPlan {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        let au_dessus = origine.y - self.hauteur;
        if au_dessus < 0.0 || direction.y >= -1e-6 {
            return None;
        }
        let t = au_dessus / -direction.y;
        (t <= longueur).then(|| Contact {
            distance: t,
            point: origine + direction * t,
            normale: Vec3::Y,
            adherence: self.adherence,
        })
    }
}

/// Sol donné par une fonction de hauteur `h(x, z)` (terrain, rampe de banc d'essai).
pub struct SolHauteur<F: Fn(f32, f32) -> f32> {
    /// Hauteur du sol (m) en (x, z).
    pub hauteur: F,
    /// Adhérence relative.
    pub adherence: f32,
}

impl<F: Fn(f32, f32) -> f32> SolHauteur<F> {
    fn au_dessus(&self, p: Vec3) -> f32 {
        p.y - (self.hauteur)(p.x, p.z)
    }

    /// Normale du sol en (x, z), par différences finies.
    pub fn normale(&self, x: f32, z: f32) -> Vec3 {
        let e = 0.05;
        let h = &self.hauteur;
        let dx = (h(x + e, z) - h(x - e, z)) / (2.0 * e);
        let dz = (h(x, z + e) - h(x, z - e)) / (2.0 * e);
        Vec3::new(-dx, 1.0, -dz).normalize()
    }
}

impl<F: Fn(f32, f32) -> f32> Sol for SolHauteur<F> {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        if self.au_dessus(origine) < 0.0 {
            return None;
        }
        let fin = origine + direction * longueur;
        if self.au_dessus(fin) > 0.0 {
            return None;
        }
        // Dichotomie : le rayon est court (une roue, un coin de caisse), 20 itérations = précision sous le mm.
        let (mut a, mut b) = (0.0_f32, longueur);
        for _ in 0..20 {
            let m = 0.5 * (a + b);
            if self.au_dessus(origine + direction * m) > 0.0 {
                a = m;
            } else {
                b = m;
            }
        }
        let point = origine + direction * b;
        Some(Contact {
            distance: b,
            point,
            normale: self.normale(point.x, point.z),
            adherence: self.adherence,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boite(centre: Vec3, demi: Vec3) -> Boite {
        Boite {
            centre,
            rotation: Quat::IDENTITY,
            demi,
        }
    }

    #[test]
    fn boites_separees_sans_plan() {
        let mur = boite(Vec3::ZERO, Vec3::new(5.0, 1.0, 0.1));
        let caisse = boite(Vec3::new(0.0, 0.0, 3.0), Vec3::new(1.0, 0.7, 2.4));
        assert!(plan_boite_contre_boite(&mur, &caisse, 1.0, 0).is_none());
    }

    #[test]
    fn plan_de_la_face_la_moins_enfoncee() {
        // Caisse entrée de 10 cm dans la face +Z d'un mur épais de 20 cm.
        let mur = boite(Vec3::ZERO, Vec3::new(5.0, 1.0, 0.1));
        let caisse = boite(Vec3::new(0.3, 0.2, 2.4), Vec3::new(1.0, 0.7, 2.4));
        let p = plan_boite_contre_boite(&mur, &caisse, 0.8, 7).expect("contact");
        assert!((p.normale - Vec3::Z).length() < 1e-5, "{p:?}");
        assert!((p.point.z - 0.1).abs() < 1e-5, "{p:?}");
        assert_eq!((p.adherence, p.id), (0.8, 7));
        // Même contact vu de l'autre côté : normale inversée.
        let caisse = boite(Vec3::new(0.0, 0.0, -2.4), Vec3::new(1.0, 0.7, 2.4));
        let p = plan_boite_contre_boite(&mur, &caisse, 1.0, 0).expect("contact");
        assert!((p.normale + Vec3::Z).length() < 1e-5, "{p:?}");
    }

    #[test]
    fn coins_dans_un_ordre_fixe() {
        let b = boite(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 0.5, 2.0));
        let c = b.coins();
        assert_eq!(c[0], Vec3::new(0.0, 1.5, 1.0));
        assert_eq!(c[7], Vec3::new(2.0, 2.5, 5.0));
        assert!((b.rayon_sur(Vec3::Y) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn plan_touche_sous_l_origine() {
        let s = SolPlan::default();
        let c = s.lancer(Vec3::new(1.0, 0.5, 2.0), -Vec3::Y, 1.0).expect("touche");
        assert!((c.distance - 0.5).abs() < 1e-6);
        assert!(
            s.lancer(Vec3::new(0.0, 2.0, 0.0), -Vec3::Y, 1.0).is_none(),
            "trop court"
        );
        assert!(
            s.lancer(Vec3::new(0.0, -0.1, 0.0), -Vec3::Y, 1.0).is_none(),
            "sous le sol"
        );
    }

    #[test]
    fn pente_de_la_fonction_de_hauteur() {
        let s = SolHauteur {
            hauteur: |_x: f32, z: f32| -0.1 * z,
            adherence: 1.0,
        };
        let c = s.lancer(Vec3::new(0.0, 1.0, 5.0), -Vec3::Y, 3.0).expect("touche");
        assert!((c.point.y + 0.5).abs() < 1e-3);
        let attendu = Vec3::new(0.0, 1.0, 0.1).normalize();
        assert!((c.normale - attendu).length() < 1e-3);
    }
}

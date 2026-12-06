//! Vues de caméra partagées par l'éditeur et le jeu : 1re personne, 3e personne proche / moyenne / éloignée, libre.
//!
//! Spec : `mcf/docs/camera-vues.md`. Ce module calcule seulement la pose de la caméra. Il ne lit ni le clavier ni
//! la souris et ne touche pas au rendu : chaque client lit ses entrées, appelle [`EtatVues::avancer`] et écrit le
//! `Transform` de sa caméra.
//!
//! Angles : convention de Bevy, `Quat::from_euler(EulerRot::YXZ, lacet, tangage, 0)` ; tangage négatif = regard
//! vers le bas. À pied et en vue libre, les angles sont absolus (monde). En véhicule, à la 1re personne, ils sont
//! relatifs au véhicule ; à la 3e personne, absolus, et la caméra revient derrière le véhicule.

use bevy::math::ops;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// Les cinq vues, dans l'ordre de la touche « vue suivante ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Vue {
    /// Œil du personnage ou du conducteur.
    PremierePersonne,
    /// 3e personne, près.
    Proche,
    /// 3e personne, distance moyenne.
    Moyenne,
    /// 3e personne, loin.
    Eloignee,
    /// Détachée : ne suit plus rien (vidéos). Seulement si [`EtatVues::libre_autorisee`].
    Libre,
}

impl Vue {
    const ORDRE: [Vue; 5] = [
        Vue::PremierePersonne,
        Vue::Proche,
        Vue::Moyenne,
        Vue::Eloignee,
        Vue::Libre,
    ];

    /// Nom affiché.
    pub fn nom(self) -> &'static str {
        match self {
            Vue::PremierePersonne => "1re personne",
            Vue::Proche => "3e personne, proche",
            Vue::Moyenne => "3e personne, moyenne",
            Vue::Eloignee => "3e personne, éloignée",
            Vue::Libre => "libre",
        }
    }
}

/// Contexte du joueur. La vue choisie est gardée par contexte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Contexte {
    /// À pied.
    APied,
    /// Véhicule terrestre.
    Vehicule,
    /// Hélicoptère, avion.
    Vol,
}

impl Contexte {
    fn indice(self) -> usize {
        match self {
            Contexte::APied => 0,
            Contexte::Vehicule => 1,
            Contexte::Vol => 2,
        }
    }
}

/// Forme de la cible suivie.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gabarit {
    /// Personnage.
    Pieton {
        /// Hauteur du point regardé au-dessus de l'origine (pieds), m.
        hauteur_visee: f32,
        /// Œil (monde), par exemple l'os de la tête + 0,10 m. `None` : origine + 1,62 m.
        oeil: Option<Vec3>,
    },
    /// Véhicule (origine du modèle au sol, avant = −Z).
    Vehicule {
        /// Dimensions de la caisse : largeur, hauteur, longueur (m), comme `Fiche::dimensions_m`. Non fiables :
        /// bornées avant usage.
        dimensions: Vec3,
        /// Socket `SOCK_SIEGE_CONDUCTEUR` dans le repère du modèle. Ignoré s'il sort de la caisse.
        siege: Option<Vec3>,
    },
}

/// Pose de la cible à cette image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseCible {
    /// Origine (monde) : pieds du personnage, origine du modèle du véhicule.
    pub position: Vec3,
    /// Rotation (monde).
    pub rotation: Quat,
    /// Forme.
    pub gabarit: Gabarit,
}

/// Entrées de cette image, déjà filtrées par le client (interface, focus, clic droit).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EntreesVue {
    /// Rotation demandée (rad) : `x` = lacet (positif = à gauche), `y` = tangage (positif = vers le haut).
    pub regard: Vec2,
    /// Crans de molette (positif = rapprocher).
    pub molette: f32,
    /// Vue libre : déplacement voulu dans le repère de la caméra (`x` droite, `y` haut, `z` arrière), de −1 à 1.
    pub deplacement: Vec3,
    /// Vue libre : vitesse ×4.
    pub vite: bool,
}

/// Décor que la caméra ne traverse pas.
pub trait Obstacle {
    /// Première paroi touchée sur le segment `de` → `vers` : fraction du segment, de 0 à 1.
    fn lancer(&self, de: Vec3, vers: Vec3) -> Option<f32>;
    /// Hauteur du sol sous `(x, z)`, si connue.
    fn hauteur_sol(&self, _x: f32, _z: f32) -> Option<f32> {
        None
    }
}

/// Aucun décor.
pub struct SansObstacle;

impl Obstacle for SansObstacle {
    fn lancer(&self, _de: Vec3, _vers: Vec3) -> Option<f32> {
        None
    }
}

/// Distances à pied (m) : proche, moyenne, éloignée.
const DISTANCES_PIED: [f32; 3] = [2.0, 3.8, 6.5];
/// Distances en véhicule, en multiples de la demi-diagonale de la caisse.
const FACTEURS_VEHICULE: [f32; 3] = [2.2, 3.2, 4.8];
/// Décalage latéral « par-dessus l'épaule » à pied (m).
const EPAULE: f32 = 0.35;
/// Molette : facteur de distance permis dans une vue, et pas par cran.
const ZOOM: (f32, f32) = (0.7, 1.3);
const PAS_ZOOM: f32 = 0.06;
/// Tangage permis à la 3e personne (rad).
const TANGAGE_3E: (f32, f32) = (-1.05, 0.52);
/// Tangage au départ : à pied, en véhicule (rad).
const TANGAGE_DEPART: [f32; 2] = [-0.28, -0.22];
/// 1re personne en véhicule : regard libre, lacet ± 150°, tangage ± 60°.
const LACET_1RE: f32 = 150.0 * PI / 180.0;
const TANGAGE_1RE: f32 = 60.0 * PI / 180.0;
/// Hauteur de l'œil au-dessus de l'assise (m) et au-dessus des pieds (m).
const OEIL_SIEGE: f32 = 0.62;
const OEIL_PIED: f32 = 1.62;
/// Délai sans regard avant le retour vers l'avant / derrière le véhicule (s), et raideur du retour (1/s).
const DELAI_RETOUR: f32 = 1.5;
const RETOUR: f32 = 3.0;
/// Raideur du suivi du point regardé à pied, et de la rotation affichée (1/s) : valeurs de `rtl_camera`.
const SUIVI: f32 = 14.0;
const ROTATION: f32 = 30.0;
/// Anti-mur : distance gardée avant la paroi, distance minimale au point regardé (m).
const RECUL_PAROI: f32 = 0.2;
const DISTANCE_PAROI_MIN: f32 = 0.3;
/// Hauteur minimale au-dessus du sol (m).
const AU_DESSUS_SOL: f32 = 0.3;
/// Vue libre : vitesse (m/s).
const VITESSE_LIBRE: f32 = 8.0;
/// Bornes des dimensions d'un véhicule (m).
const DIMENSION: (f32, f32) = (0.5, 30.0);
/// Dimensions d'une berline, si la fiche donne des valeurs non finies.
const DIMENSIONS_DEFAUT: Vec3 = Vec3::new(1.9, 1.45, 4.5);
/// Marge du socket autour de la caisse (m).
const MARGE_SIEGE: f32 = 0.3;

/// État des vues d'un joueur.
#[derive(Debug, Clone)]
pub struct EtatVues {
    /// La vue libre est permise. Éditeur : toujours. Jeu : solo ou compte admin, valeur du serveur.
    pub libre_autorisee: bool,
    contexte: Contexte,
    vues: [Vue; 3],
    lacet: f32,
    tangage: f32,
    lacet_vu: f32,
    tangage_vu: f32,
    zoom: f32,
    recul: f32,
    vise: Option<Vec3>,
    sans_regard: f32,
    recadrer: bool,
    libre: Option<Vec3>,
    derniere: Transform,
}

impl Default for EtatVues {
    fn default() -> Self {
        Self::nouveau(Contexte::APied)
    }
}

impl EtatVues {
    /// Nouvel état : 3e personne moyenne partout.
    pub fn nouveau(contexte: Contexte) -> Self {
        Self {
            libre_autorisee: false,
            contexte,
            vues: [Vue::Moyenne; 3],
            lacet: 0.0,
            tangage: TANGAGE_DEPART[0],
            lacet_vu: 0.0,
            tangage_vu: TANGAGE_DEPART[0],
            zoom: 1.0,
            recul: f32::MAX,
            vise: None,
            sans_regard: DELAI_RETOUR,
            recadrer: true,
            libre: None,
            derniere: Transform::IDENTITY,
        }
    }

    /// Contexte en cours.
    pub fn contexte(&self) -> Contexte {
        self.contexte
    }

    /// Vue en cours.
    pub fn vue(&self) -> Vue {
        self.vues[self.contexte.indice()]
    }

    /// Dernière pose calculée.
    pub fn derniere(&self) -> Transform {
        self.derniere
    }

    /// Change de contexte (entrer dans un véhicule, en sortir) : reprend la vue gardée pour ce contexte.
    pub fn changer_contexte(&mut self, contexte: Contexte) {
        if contexte != self.contexte {
            self.contexte = contexte;
            self.recadrer = true;
        }
        if self.vue() == Vue::Libre && !self.libre_autorisee {
            self.vues[contexte.indice()] = Vue::Moyenne;
        }
    }

    /// Cadrage neuf à la prochaine image (entrée dans un autre véhicule) : derrière la cible, sans transition.
    pub fn recadrer(&mut self) {
        self.recadrer = true;
    }

    /// Choisit une vue (la vue libre sans autorisation est refusée).
    pub fn choisir(&mut self, vue: Vue) {
        if vue == Vue::Libre && !self.libre_autorisee {
            return;
        }
        let avant = self.vue();
        if vue == avant {
            return;
        }
        self.vues[self.contexte.indice()] = vue;
        self.zoom = 1.0;
        if vue == Vue::Libre {
            // Départ de la vue libre : là où était la caméra.
            self.libre = Some(self.derniere.translation);
            let (lacet, tangage, _) = self.derniere.rotation.to_euler(EulerRot::YXZ);
            self.lacet = lacet;
            self.tangage = tangage;
            self.lacet_vu = lacet;
            self.tangage_vu = tangage;
        } else if avant == Vue::Libre || self.contexte != Contexte::APied || avant == Vue::PremierePersonne {
            // En véhicule, les angles de la 1re personne sont relatifs : on repart d'un cadrage propre.
            self.recadrer = true;
        }
    }

    /// Vue suivante (touche C).
    pub fn vue_suivante(&mut self) {
        let i = Vue::ORDRE.iter().position(|v| *v == self.vue()).unwrap_or(0);
        let mut suivante = Vue::ORDRE[(i + 1) % Vue::ORDRE.len()];
        if suivante == Vue::Libre && !self.libre_autorisee {
            suivante = Vue::ORDRE[0];
        }
        self.choisir(suivante);
    }

    /// Avance d'une image et rend la pose de la caméra.
    pub fn avancer(
        &mut self,
        cible: &PoseCible,
        entrees: &EntreesVue,
        dt: f32,
        obstacle: &impl Obstacle,
    ) -> Transform {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        let entrees = filtrer(entrees);
        if !cible.position.is_finite() || !cible.rotation.is_finite() {
            return self.derniere;
        }
        let pose = match self.vue() {
            Vue::Libre => self.avancer_libre(&entrees, dt, obstacle),
            Vue::PremierePersonne => self.avancer_1re(cible, &entrees, dt),
            vue => self.avancer_3e(vue, cible, &entrees, dt, obstacle),
        };
        self.recadrer = false;
        self.derniere = pose;
        pose
    }

    /// Regard de l'image. `relatif` : angle au véhicule, borné ensuite, jamais replié (un grand geste de souris
    /// ferait sinon passer le regard de +150° à −150°).
    fn tourner(&mut self, entrees: &EntreesVue, dt: f32, relatif: bool) {
        if entrees.regard != Vec2::ZERO {
            self.lacet += entrees.regard.x;
            if !relatif {
                self.lacet = normaliser(self.lacet);
            }
            self.tangage += entrees.regard.y;
            self.sans_regard = 0.0;
        } else {
            self.sans_regard += dt;
        }
    }

    fn avancer_libre(&mut self, entrees: &EntreesVue, dt: f32, obstacle: &impl Obstacle) -> Transform {
        self.tourner(entrees, dt, false);
        self.tangage = self.tangage.clamp(-1.55, 1.55);
        let rotation = Quat::from_euler(EulerRot::YXZ, self.lacet, self.tangage, 0.0);
        let vitesse = VITESSE_LIBRE * if entrees.vite { 4.0 } else { 1.0 };
        let mut p =
            self.libre.unwrap_or(self.derniere.translation) + rotation * entrees.deplacement * vitesse * dt;
        if let Some(sol) = obstacle.hauteur_sol(p.x, p.z) {
            p.y = p.y.max(sol + AU_DESSUS_SOL);
        }
        self.libre = Some(p);
        Transform::from_translation(p).with_rotation(rotation)
    }

    fn avancer_1re(&mut self, cible: &PoseCible, entrees: &EntreesVue, dt: f32) -> Transform {
        match cible.gabarit {
            Gabarit::Pieton { oeil, .. } => {
                if self.recadrer {
                    self.lacet = lacet_de(cible.rotation);
                    self.tangage = 0.0;
                }
                self.tourner(entrees, dt, false);
                self.tangage = self.tangage.clamp(-1.45, 1.45);
                let oeil = oeil
                    .filter(|o| o.is_finite() && o.distance(cible.position) < 3.0)
                    .unwrap_or(cible.position + Vec3::Y * OEIL_PIED);
                Transform::from_translation(oeil).with_rotation(Quat::from_euler(
                    EulerRot::YXZ,
                    self.lacet,
                    self.tangage,
                    0.0,
                ))
            }
            Gabarit::Vehicule { dimensions, siege } => {
                if self.recadrer {
                    self.lacet = 0.0;
                    self.tangage = 0.0;
                }
                self.tourner(entrees, dt, true);
                self.lacet = self.lacet.clamp(-LACET_1RE, LACET_1RE);
                self.tangage = self.tangage.clamp(-TANGAGE_1RE, TANGAGE_1RE);
                if self.sans_regard > DELAI_RETOUR {
                    let k = 1.0 - ops::exp(-RETOUR * dt);
                    self.lacet -= self.lacet * k;
                    self.tangage -= self.tangage * k;
                }
                let local = siege_valide(dimensions, siege) + Vec3::Y * OEIL_SIEGE;
                let rotation =
                    cible.rotation * Quat::from_euler(EulerRot::YXZ, self.lacet, self.tangage, 0.0);
                Transform::from_translation(cible.position + cible.rotation * local).with_rotation(rotation)
            }
        }
    }

    fn avancer_3e(
        &mut self,
        vue: Vue,
        cible: &PoseCible,
        entrees: &EntreesVue,
        dt: f32,
        obstacle: &impl Obstacle,
    ) -> Transform {
        let rang = match vue {
            Vue::Proche => 0,
            Vue::Moyenne => 1,
            _ => 2,
        };
        let (base, vise_voulu, epaule, vehicule) = match cible.gabarit {
            Gabarit::Pieton { hauteur_visee, .. } => {
                let h = if hauteur_visee.is_finite() {
                    hauteur_visee.clamp(0.0, 3.0)
                } else {
                    1.5
                };
                (DISTANCES_PIED[rang], cible.position + Vec3::Y * h, EPAULE, false)
            }
            Gabarit::Vehicule { dimensions, .. } => {
                let d = dimensions_valides(dimensions);
                let r = 0.5 * d.length();
                (
                    FACTEURS_VEHICULE[rang] * r,
                    cible.position + Vec3::Y * (0.6 * d.y),
                    0.0,
                    true,
                )
            }
        };
        if entrees.molette != 0.0 {
            self.zoom = (self.zoom - entrees.molette * PAS_ZOOM).clamp(ZOOM.0, ZOOM.1);
        }
        let distance = base * self.zoom;
        let recadrer = self.recadrer || self.vise.is_none();
        if recadrer {
            self.lacet = lacet_de(cible.rotation);
            self.tangage = TANGAGE_DEPART[usize::from(vehicule)];
        }
        self.tourner(entrees, dt, false);
        self.tangage = self.tangage.clamp(TANGAGE_3E.0, TANGAGE_3E.1);
        if vehicule && self.sans_regard > DELAI_RETOUR {
            let avant = cible.rotation * Vec3::NEG_Z;
            if avant.xz().length_squared() > 1e-4 {
                let voulu = lacet_de(cible.rotation);
                self.lacet = rapprocher(self.lacet, voulu, 1.0 - ops::exp(-RETOUR * dt));
            }
        }
        let k = 1.0 - ops::exp(-SUIVI * dt);
        let kr = 1.0 - ops::exp(-ROTATION * dt);
        // En véhicule, le point regardé colle à la cible : à 150 km/h, un suivi lissé laisserait la caméra 3 m
        // en arrière de sa distance.
        let vise = match self.vise {
            Some(v) if !recadrer && !vehicule => v.lerp(vise_voulu, k),
            _ => vise_voulu,
        };
        self.vise = Some(vise);
        if recadrer {
            self.lacet_vu = self.lacet;
            self.tangage_vu = self.tangage;
        } else {
            self.lacet_vu = rapprocher(self.lacet_vu, self.lacet, kr);
            self.tangage_vu += (self.tangage - self.tangage_vu) * kr;
        }
        let rotation = Quat::from_euler(EulerRot::YXZ, self.lacet_vu, self.tangage_vu, 0.0);
        let mut position = vise + rotation * Vec3::new(epaule, 0.0, distance);
        if let Some(sol) = obstacle.hauteur_sol(position.x, position.z) {
            position.y = position.y.max(sol + AU_DESSUS_SOL);
        }
        // Anti-mur : rapprochement immédiat, éloignement lissé.
        let total = vise.distance(position);
        let libre = match obstacle.lancer(vise, position) {
            Some(t) if t.is_finite() => {
                (t.clamp(0.0, 1.0) * total - RECUL_PAROI).clamp(DISTANCE_PAROI_MIN.min(total), total)
            }
            _ => total,
        };
        self.recul = if recadrer || libre < self.recul {
            libre
        } else {
            self.recul + (libre - self.recul) * k
        };
        if total > 1e-4 && self.recul < total {
            position = vise + (position - vise) * (self.recul / total);
        }
        Transform::from_translation(position).with_rotation(rotation)
    }
}

/// Entrées non finies remplacées par zéro.
fn filtrer(e: &EntreesVue) -> EntreesVue {
    EntreesVue {
        regard: if e.regard.is_finite() {
            e.regard
        } else {
            Vec2::ZERO
        },
        molette: if e.molette.is_finite() { e.molette } else { 0.0 },
        deplacement: if e.deplacement.is_finite() {
            e.deplacement.clamp(Vec3::splat(-1.0), Vec3::splat(1.0))
        } else {
            Vec3::ZERO
        },
        vite: e.vite,
    }
}

/// Dimensions bornées ; valeurs non finies : berline.
fn dimensions_valides(d: Vec3) -> Vec3 {
    if d.is_finite() {
        d.clamp(Vec3::splat(DIMENSION.0), Vec3::splat(DIMENSION.1))
    } else {
        DIMENSIONS_DEFAUT
    }
}

/// Assise du conducteur (repère du modèle) : le socket s'il est dans la caisse, sinon déduite des dimensions.
fn siege_valide(dimensions: Vec3, siege: Option<Vec3>) -> Vec3 {
    let d = dimensions_valides(dimensions);
    let demi = Vec3::new(0.5 * d.x, d.y, 0.5 * d.z) + Vec3::splat(MARGE_SIEGE);
    siege
        .filter(|s| s.is_finite() && s.abs().cmple(demi).all())
        .unwrap_or(Vec3::new(-0.22 * d.x, 0.35 * d.y, -0.05 * d.z))
}

/// Lacet d'une caméra placée derrière une cible orientée par `rotation` (avant = −Z).
fn lacet_de(rotation: Quat) -> f32 {
    let avant = rotation * Vec3::NEG_Z;
    if avant.xz().length_squared() < 1e-6 {
        return 0.0;
    }
    ops::atan2(-avant.x, -avant.z)
}

/// Angle ramené dans ]−π, π].
fn normaliser(a: f32) -> f32 {
    let r = a.rem_euclid(TAU);
    if r > PI { r - TAU } else { r }
}

/// Angle `a` rapproché de `b` d'une fraction `k`, par le plus court chemin.
fn rapprocher(a: f32, b: f32, k: f32) -> f32 {
    normaliser(a + ((b - a + PI).rem_euclid(TAU) - PI) * k)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn berline(position: Vec3, rotation: Quat) -> PoseCible {
        PoseCible {
            position,
            rotation,
            gabarit: Gabarit::Vehicule {
                dimensions: Vec3::new(1.9, 1.4, 4.5),
                siege: None,
            },
        }
    }

    fn pieton(position: Vec3) -> PoseCible {
        PoseCible {
            position,
            rotation: Quat::IDENTITY,
            gabarit: Gabarit::Pieton {
                hauteur_visee: 1.5,
                oeil: None,
            },
        }
    }

    /// Mur plein au plan z = `z`.
    struct Mur {
        z: f32,
    }

    impl Obstacle for Mur {
        fn lancer(&self, de: Vec3, vers: Vec3) -> Option<f32> {
            if (de.z - self.z) * (vers.z - self.z) >= 0.0 {
                return None;
            }
            Some((self.z - de.z) / (vers.z - de.z))
        }
        fn hauteur_sol(&self, _x: f32, _z: f32) -> Option<f32> {
            Some(0.0)
        }
    }

    #[test]
    fn cycle_des_vues_sans_et_avec_la_vue_libre() {
        let mut e = EtatVues::nouveau(Contexte::Vehicule);
        assert_eq!(e.vue(), Vue::Moyenne);
        let mut vues = vec![];
        for _ in 0..5 {
            e.vue_suivante();
            vues.push(e.vue());
        }
        assert_eq!(
            vues,
            [
                Vue::Eloignee,
                Vue::PremierePersonne,
                Vue::Proche,
                Vue::Moyenne,
                Vue::Eloignee
            ]
        );
        e.libre_autorisee = true;
        e.vue_suivante();
        assert_eq!(e.vue(), Vue::Libre);
        e.vue_suivante();
        assert_eq!(e.vue(), Vue::PremierePersonne);
    }

    #[test]
    fn libre_refusee_sans_autorisation_et_retiree_au_changement_de_contexte() {
        let mut e = EtatVues::nouveau(Contexte::APied);
        e.choisir(Vue::Libre);
        assert_eq!(e.vue(), Vue::Moyenne);
        e.libre_autorisee = true;
        e.choisir(Vue::Libre);
        assert_eq!(e.vue(), Vue::Libre);
        e.libre_autorisee = false;
        e.changer_contexte(Contexte::APied);
        assert_eq!(e.vue(), Vue::Moyenne);
    }

    #[test]
    fn vue_gardee_par_contexte() {
        let mut e = EtatVues::nouveau(Contexte::APied);
        e.choisir(Vue::Proche);
        e.changer_contexte(Contexte::Vehicule);
        e.choisir(Vue::PremierePersonne);
        e.changer_contexte(Contexte::APied);
        assert_eq!(e.vue(), Vue::Proche);
        e.changer_contexte(Contexte::Vehicule);
        assert_eq!(e.vue(), Vue::PremierePersonne);
    }

    #[test]
    fn distances_en_vehicule_croissantes_et_derriere_lui() {
        let mut e = EtatVues::nouveau(Contexte::Vehicule);
        let c = berline(Vec3::ZERO, Quat::IDENTITY);
        let mut distances = vec![];
        for vue in [Vue::Proche, Vue::Moyenne, Vue::Eloignee] {
            e.choisir(vue);
            let t = e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
            // Avant = −Z : la caméra est derrière, en +Z, et regarde vers −Z.
            assert!(t.translation.z > 0.0, "{vue:?} {t:?}");
            assert!((t.rotation * Vec3::NEG_Z).z < 0.0);
            distances.push(t.translation.distance(Vec3::Y * 0.6 * 1.4));
        }
        assert!(
            distances[0] < distances[1] && distances[1] < distances[2],
            "{distances:?}"
        );
        // Berline 1,9 × 1,4 × 4,5 m : demi-diagonale 2,54 m, proche ≈ 5,6 m.
        assert!((distances[0] - 5.59).abs() < 0.05, "{distances:?}");
    }

    #[test]
    fn retour_derriere_le_vehicule_apres_le_delai() {
        let mut e = EtatVues::nouveau(Contexte::Vehicule);
        let mut c = berline(Vec3::ZERO, Quat::IDENTITY);
        e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        // Le véhicule tourne de 90° à gauche.
        c.rotation = Quat::from_rotation_y(PI / 2.0);
        // Le joueur regarde ailleurs : pas de retour pendant le délai.
        let regard = EntreesVue {
            regard: Vec2::new(0.5, 0.0),
            ..default()
        };
        e.avancer(&c, &regard, DT, &SansObstacle);
        let lacet_regard = e.lacet;
        for _ in 0..30 {
            e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        }
        assert!((e.lacet - lacet_regard).abs() < 1e-5, "retour avant le délai");
        for _ in 0..300 {
            e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        }
        assert!((e.lacet - PI / 2.0).abs() < 0.01, "lacet {}", e.lacet);
    }

    #[test]
    fn anti_mur_et_au_dessus_du_sol() {
        let mut e = EtatVues::nouveau(Contexte::APied);
        e.choisir(Vue::Eloignee);
        let c = pieton(Vec3::ZERO);
        let t = e.avancer(&c, &EntreesVue::default(), DT, &Mur { z: 2.0 });
        assert!(t.translation.z < 2.0 - 0.1, "{t:?}");
        assert!(t.translation.y >= AU_DESSUS_SOL);
        // Sans mur, la caméra repart en douceur, pas d'un coup.
        let t2 = e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        assert!(t2.translation.z < 5.0, "{t2:?}");
    }

    #[test]
    fn premiere_personne_au_siege_et_socket_hors_caisse_ignore() {
        let mut e = EtatVues::nouveau(Contexte::Vehicule);
        e.choisir(Vue::PremierePersonne);
        let mut c = berline(Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY);
        let t = e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        assert!(t.translation.x < 10.0, "conduite à gauche : {t:?}");
        assert!((t.translation.y - (0.35 * 1.4 + OEIL_SIEGE)).abs() < 1e-4);
        c.gabarit = Gabarit::Vehicule {
            dimensions: Vec3::new(1.9, 1.4, 4.5),
            siege: Some(Vec3::new(-0.4, 0.5, -0.2)),
        };
        let t = e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        assert!((t.translation - Vec3::new(9.6, 0.5 + OEIL_SIEGE, -0.2)).length() < 1e-4);
        c.gabarit = Gabarit::Vehicule {
            dimensions: Vec3::new(1.9, 1.4, 4.5),
            siege: Some(Vec3::new(0.0, 50.0, 0.0)),
        };
        let t = e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        assert!(t.translation.y < 2.0, "socket absurde ignoré : {t:?}");
    }

    #[test]
    fn regard_borne_et_retour_vers_l_avant_en_premiere_personne() {
        let mut e = EtatVues::nouveau(Contexte::Vehicule);
        e.choisir(Vue::PremierePersonne);
        let c = berline(Vec3::ZERO, Quat::IDENTITY);
        let tour = EntreesVue {
            regard: Vec2::new(10.0, 10.0),
            ..default()
        };
        e.avancer(&c, &tour, DT, &SansObstacle);
        assert!(e.lacet <= LACET_1RE && e.tangage <= TANGAGE_1RE);
        for _ in 0..600 {
            e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        }
        assert!(e.lacet.abs() < 0.01 && e.tangage.abs() < 0.01);
    }

    #[test]
    fn vue_libre_reste_en_place_quand_la_cible_part() {
        let mut e = EtatVues::nouveau(Contexte::Vehicule);
        e.libre_autorisee = true;
        let mut c = berline(Vec3::ZERO, Quat::IDENTITY);
        let depart = e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        e.choisir(Vue::Libre);
        c.position = Vec3::new(0.0, 0.0, -100.0);
        let t = e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        assert!(t.translation.distance(depart.translation) < 1e-4);
        assert!(t.rotation.angle_between(depart.rotation) < 1e-3);
        // Déplacement vers l'avant de la caméra pendant 1 s : 8 m.
        let avance = EntreesVue {
            deplacement: Vec3::NEG_Z,
            ..default()
        };
        for _ in 0..60 {
            e.avancer(&c, &avance, DT, &SansObstacle);
        }
        let d = e.derniere().translation.distance(depart.translation);
        assert!((d - 8.0).abs() < 0.05, "{d}");
    }

    #[test]
    fn valeurs_non_finies_sans_effet() {
        let mut e = EtatVues::nouveau(Contexte::Vehicule);
        let c = berline(Vec3::ZERO, Quat::IDENTITY);
        let avant = e.avancer(&c, &EntreesVue::default(), DT, &SansObstacle);
        let folles = EntreesVue {
            regard: Vec2::new(f32::NAN, 0.0),
            molette: f32::INFINITY,
            deplacement: Vec3::NAN,
            vite: true,
        };
        let t = e.avancer(&c, &folles, f32::NAN, &SansObstacle);
        assert!(t.translation.is_finite() && t.rotation.is_finite());
        assert!(t.translation.distance(avant.translation) < 1e-3);
        let mut c2 = c;
        c2.gabarit = Gabarit::Vehicule {
            dimensions: Vec3::new(f32::NAN, 1e9, -3.0),
            siege: Some(Vec3::INFINITY),
        };
        let t = e.avancer(&c2, &EntreesVue::default(), DT, &SansObstacle);
        assert!(t.translation.is_finite());
        c2.position = Vec3::NAN;
        assert_eq!(
            e.avancer(&c2, &EntreesVue::default(), DT, &SansObstacle),
            e.derniere()
        );
    }
}

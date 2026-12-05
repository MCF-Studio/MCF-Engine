//! Toile des voiles : la voile **vit** au vent, se déploie et se range. Déformation des sommets sur le CPU.
//!
//! Pas de simulation de tissu (MCF-Tissu arrive en phase 7) : chaque sommet est replacé à chaque image par une
//! fonction pure ([`position`]) de sa place au repos ([`SommetToile`]) et d'un petit état par voile
//! ([`EtatToile`]). Cet état avance à pas fixe (`FixedUpdate`) d'après la voilure, le vent apparent, le
//! faseyement et le côté gonflé calculés par la simulation. Rien ne diverge, la cadence d'images ne change rien :
//! même suite d'entrées, même toile.
//!
//! - **Déploiement** : une voile carrée tombe de sa vergue (pesanteur), rebondit et claque quand ses écoutes la
//!   retiennent, ondule, puis se gonfle. Ferlée, l'équipage la remonte en rouleau sous la vergue. Une voile
//!   longitudinale (foc, aurique) se hisse à la main ; amenée, elle tombe en plis sur sa bordure.
//! - **Au vent** : le creux du modèle (le gonflement dessiné dans le glTF) suit le vent apparent, du côté sous le
//!   vent (la voile passe d'un bord à l'autre en claquant) ; elle respire avec les rafales ; des ondulations
//!   permanentes courent dessus, plus vives sur les bords libres (chute, bordure) ; elle fasèye (ondes rapides du
//!   guindant vers la chute) quand le vent est dans l'axe ou qu'elle est mal bordée ; tout est plus fort en
//!   tempête.
//! - Normales recalculées depuis les triangles : le creux est éclairé juste et la voile porte une ombre exacte.
//!
//! Coût mesuré dans [`CoutToiles`] (temps CPU de la déformation, normales et écriture des maillages comprises).

use std::f32::consts::{PI, TAU};

use bevy::math::{Affine3A, ops};
use bevy::mesh::VertexAttributeValues;
use bevy::platform::time::Instant;
use bevy::prelude::*;

use crate::physique::{Barre, EtatNavigation, Navire};
use crate::rendu::VoileRendu;
use crate::voile::TypeVoile;

/// Accélération de la toile qui tombe, en part de sa hauteur par s² (l'air et les cargues la freinent).
pub const CHUTE_ACCEL: f32 = 1.8;
/// Vitesse maximale de la toile qui tombe (part de sa hauteur par seconde).
pub const CHUTE_VITESSE_MAX: f32 = 1.25;
/// Vitesse de l'équipage qui hisse ou remonte la toile (part de sa hauteur par seconde).
pub const EQUIPAGE_VITESSE: f32 = 0.45;
/// Accélération de l'équipage (part de sa hauteur par s²).
pub const EQUIPAGE_ACCEL: f32 = 1.2;
/// Part de la vitesse rendue au rebond quand les écoutes arrêtent la chute.
pub const REBOND: f32 = 0.3;
/// Creux d'une voile modélisée plate, en part de sa plus petite dimension.
pub const CREUX_ANALYTIQUE: f32 = 0.15;

/// Pas lissé entre `a` et `b`.
fn lisse(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Un sommet de la toile, mesuré une fois à la construction (repère du navire, voile au repos).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SommetToile {
    /// Position sans creux : le sommet ramené sur la corde de son rang.
    pub plat: Vec3,
    /// Normale horizontale de la voile à ce sommet, orientée comme [`crate::Voile::normale`].
    pub normale: Vec3,
    /// En travers, 0 à 1 : voile carrée, de bâbord (−Z) à tribord ; longitudinale, du guindant à la chute.
    pub u: f32,
    /// Le long de la toile, 0 à 1, depuis le bord où elle se range : voile carrée, de la vergue vers la
    /// bordure ; longitudinale, de la bordure vers la tête.
    pub v: f32,
    /// Largeur de la voile à la hauteur du sommet (m).
    pub largeur: f32,
    /// Hauteur de toile au droit du sommet (m).
    pub longueur: f32,
    /// Creux du modèle à ce sommet, en part du creux maximal ([`ParamsToile::creux`]), signé.
    pub profil: f32,
}

/// Mesures d'une voile entière.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamsToile {
    /// Type.
    pub type_voile: TypeVoile,
    /// Creux maximal quand la voile est pleine (m).
    pub creux: f32,
    /// Direction (repère du navire) dans laquelle `v` croît : voile carrée, vers le bas ; longitudinale, du
    /// point d'amure vers la tête, le long du guindant.
    pub sens_v: Vec3,
    /// Rayon du rouleau de toile ferlée (m), voile carrée.
    pub rayon_rouleau: f32,
}

/// Profil de creux d'une voile modélisée plate (0 sur les bords tenus, 1 au plus creux).
fn profil_analytique(type_voile: TypeVoile, u: f32, v: f32) -> f32 {
    match type_voile {
        TypeVoile::Carree => {
            ops::powf(ops::sin(PI * u).max(0.0), 0.85) * ops::sin(0.75 * PI * v) * lisse(0.0, 0.12, v)
        }
        // Creux maximal vers 40 % de la corde depuis le guindant.
        TypeVoile::Longitudinale => {
            ops::sin(PI * ops::powf(u.max(0.0), 0.7))
                * ops::sin(PI * (0.06 + 0.82 * v))
                * lisse(0.0, 0.15, 1.0 - v)
        }
    }
}

/// Mesure la toile d'une voile d'après ses sommets (repère du navire, voile au repos) : par rangs horizontaux
/// (largeur, corde, creux du modèle) et par colonnes (hauteur de toile). `None` si la voile est dégénérée.
pub fn analyser(type_voile: TypeVoile, points: &[Vec3]) -> Option<(ParamsToile, Vec<SommetToile>)> {
    let n = points.len();
    if n < 3 || points.iter().any(|p| !p.is_finite()) {
        return None;
    }
    let carree = type_voile == TypeVoile::Carree;
    let travers = |p: Vec3| if carree { p.z } else { p.x };
    let (min, max) = points
        .iter()
        .fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), p| {
            (a.min(*p), b.max(*p))
        });
    let e = max - min;
    let largeur_boite = if carree { e.z } else { e.x };
    if e.y <= 1e-3 || largeur_boite <= 1e-3 {
        return None;
    }
    // Tolérance des rangs et colonnes : un peu plus que la moitié de l'écart moyen entre sommets.
    let tol = (0.55 * (largeur_boite * e.y / n as f32).sqrt()).max(1e-3);
    let base = if carree { Vec3::X } else { Vec3::Z };
    let (mut amure, mut tete) = (Vec3::new(0.0, f32::MAX, 0.0), Vec3::new(0.0, f32::MIN, 0.0));
    let mut sommets = Vec::with_capacity(n);
    for &p in points {
        let (mut a, mut b) = (p, p);
        let (mut bas, mut haut) = (p.y, p.y);
        for &q in points {
            if (q.y - p.y).abs() < tol {
                if travers(q) < travers(a) {
                    a = q;
                }
                if travers(q) > travers(b) {
                    b = q;
                }
            }
            if (travers(q) - travers(p)).abs() < tol {
                bas = bas.min(q.y);
                haut = haut.max(q.y);
            }
        }
        // Voile carrée : la vergue est droite, la tête de chaque colonne est sur elle (même aux chutes, plus
        // étroites en haut).
        if carree {
            haut = max.y;
        }
        // Voile carrée : de −Z vers +Z ; longitudinale : du guindant (le plus en avant) vers la chute.
        let (debut, fin) = if carree { (a, b) } else { (b, a) };
        if !carree {
            if debut.y < amure.y {
                amure = debut;
            }
            if debut.y > tete.y {
                tete = debut;
            }
        }
        let corde = Vec3::new(fin.x - debut.x, 0.0, fin.z - debut.z);
        let largeur = corde.length();
        let (c, normale) = if largeur > 1e-3 {
            let c = corde / largeur;
            (c, Vec3::new(c.z, 0.0, -c.x))
        } else {
            (base.cross(Vec3::Y), base)
        };
        let creux = (p - debut).dot(normale);
        let u = if largeur > 1e-3 {
            ((p - debut).dot(c) / largeur).clamp(0.0, 1.0)
        } else {
            0.5
        };
        let longueur = haut - bas;
        let v = if longueur > 1e-3 {
            if carree {
                (haut - p.y) / longueur
            } else {
                (p.y - bas) / longueur
            }
        } else {
            0.0
        };
        sommets.push(SommetToile {
            plat: p - normale * creux,
            normale,
            u,
            v: v.clamp(0.0, 1.0),
            largeur,
            longueur,
            profil: creux,
        });
    }
    // Voile longitudinale : `v` se mesure le long du guindant, depuis la bordure (ligne amure → point d'écoute).
    // Amenée, la toile descend le long de son étai ou de son mât jusqu'à sa bordure ou sa bôme.
    let sens_v = if carree {
        Vec3::NEG_Y
    } else {
        let d = tete - amure;
        let l = d.length();
        if d.is_finite() && l > 1e-3 && d.y / l > 0.3 {
            d / l
        } else {
            Vec3::Y
        }
    };
    if !carree {
        let mi_hauteur = amure.y + 0.5 * (tete.y - amure.y);
        let horizontale = |q: Vec3| Vec2::new(q.x - amure.x, q.z - amure.z).length();
        let ecoute = points
            .iter()
            .copied()
            .filter(|q| q.y <= mi_hauteur)
            // Le plus loin de l'amure ; à égalité, le plus bas.
            .max_by(|a, b| {
                horizontale(*a)
                    .total_cmp(&horizontale(*b))
                    .then(b.y.total_cmp(&a.y))
            })
            .unwrap_or(amure);
        let bordure = (ecoute - amure).normalize_or(Vec3::NEG_X);
        let g = bordure.dot(sens_v);
        let det = 1.0 - g * g;
        let guindant = (tete - amure).length().max(1e-3);
        for s in &mut sommets {
            let d = s.plat - amure;
            let hauteur = if det > 0.05 {
                (d.dot(sens_v) - g * d.dot(bordure)) / det
            } else {
                d.y
            };
            s.v = (hauteur / guindant).clamp(0.0, 1.0);
            s.longueur = guindant;
        }
    }
    // La vergue tient la tête d'une voile carrée droite.
    if carree {
        for s in &mut sommets {
            s.profil *= lisse(0.0, 0.12, s.v);
        }
    }
    // Le creux suit le côté sous le vent donné par la simulation : un modèle gonflé vers −normale est retourné
    // (profil positif là où il est creux).
    if sommets.iter().map(|s| s.profil).sum::<f32>() < 0.0 {
        for s in &mut sommets {
            s.profil = -s.profil;
        }
    }
    let creux_modele = sommets.iter().map(|s| s.profil.abs()).fold(0.0, f32::max);
    let dimension = largeur_boite.min(e.y);
    let analytique = creux_modele < 0.02 * dimension;
    let creux = if analytique {
        CREUX_ANALYTIQUE * dimension
    } else {
        creux_modele
    };
    for s in &mut sommets {
        s.profil = if analytique {
            profil_analytique(type_voile, s.u, s.v)
        } else {
            s.profil / creux
        };
    }
    let longueur_max = sommets.iter().map(|s| s.longueur).fold(0.0, f32::max);
    Some((
        ParamsToile {
            type_voile,
            creux,
            sens_v,
            rayon_rouleau: (longueur_max * 0.03 / PI).sqrt().clamp(0.08, 0.35),
        },
        sommets,
    ))
}

/// État de la toile à un instant, pour [`position`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PoseToile {
    /// Toile établie, 0 (ferlée) à 1 (toute la hauteur).
    pub deploiement: f32,
    /// Plein, 0 (molle) à 1 (gonflée).
    pub plein: f32,
    /// Faseyement, 0 à 1.
    pub faseyement: f32,
    /// Énergie du claquement (chute arrêtée, passage d'un bord à l'autre), 0 à 1,5.
    pub claque: f32,
    /// Côté du creux, −1 à 1 (passe par 0 quand la voile change de bord).
    pub cote: f32,
    /// Tempête, 0 à 1.
    pub tempete: f32,
    /// Phases (rad, 0 à 2π) : ondulations, faseyement, claquement, balancement, respiration, puis les deux
    /// autres ondes de la toile molle (pulsations non multiples de celle du faseyement).
    pub phases: [f32; 7],
}

/// Grandeurs d'une pose communes à tous les sommets d'une voile, calculées une fois par image.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PrecalculPose {
    l: f32,
    plein: f32,
    tempete: f32,
    faseyement: f32,
    claque: f32,
    cote: f32,
    /// Creux à l'échelle de la toile établie (l^0,7).
    echelle_creux: f32,
    /// Gain du creux (plein et respiration).
    gain: f32,
    /// Part de vie de la toile (rien quand elle est ferlée).
    vie: f32,
    /// (sin, cos) de φ0, 2φ0, φ1, φ4, φ2, φ3, φ5, φ6 (même ordre que [`Spatial`]).
    phases: [(f32, f32); 8],
}

impl PrecalculPose {
    /// Précalcul d'une pose.
    pub fn de(pose: &PoseToile) -> Self {
        let l = if pose.deploiement.is_finite() {
            pose.deploiement.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let fini = |x: f32, a: f32, b: f32, defaut: f32| {
            if x.is_finite() { x.clamp(a, b) } else { defaut }
        };
        let plein = fini(pose.plein, 0.0, 1.0, 0.0);
        let tempete = fini(pose.tempete, 0.0, 1.0, 0.0);
        let ph = pose.phases.map(|x| if x.is_finite() { x } else { 0.0 });
        // Le creux respire avec les rafales.
        let respiration = (0.05 + 0.05 * tempete) * plein * ops::sin(ph[4]);
        Self {
            l,
            plein,
            tempete,
            faseyement: fini(pose.faseyement, 0.0, 1.0, 0.0),
            claque: fini(pose.claque, 0.0, 1.5, 0.0),
            cote: fini(pose.cote, -1.0, 1.0, 1.0),
            echelle_creux: ops::powf(l, 0.7),
            gain: (0.12 + 0.98 * plein) * (1.0 + respiration),
            vie: lisse(0.0, 0.25, l),
            phases: [
                ops::sin_cos(ph[0]),
                ops::sin_cos(2.0 * ph[0]),
                ops::sin_cos(ph[1]),
                ops::sin_cos(ph[4]),
                ops::sin_cos(ph[2]),
                ops::sin_cos(ph[3]),
                ops::sin_cos(ph[5]),
                ops::sin_cos(ph[6]),
            ],
        }
    }
}

/// (sin, cos) des parties spatiales des ondes d'un sommet : ondulations (deux), première onde de la toile molle,
/// poches, claquement, balancement, deuxième et troisième ondes de la toile molle. Elles ne changent qu'avec le
/// déploiement : mises en cache par voile, les sommets n'ont plus de trigonométrie à faire tant que la voilure ne
/// bouge pas.
pub type Spatial = [(f32, f32); 8];

/// Place d'un sommet sur la toile établie : (0 à 1 depuis le bord tenu, hauteur établie en m).
fn place(p: &ParamsToile, s: &SommetToile, l: f32) -> (f32, f32) {
    let longueur = s.longueur.max(0.05);
    let lh = (l * longueur).max(0.05);
    let vh = match p.type_voile {
        TypeVoile::Carree => {
            let enroule = (1.0 - l) * longueur;
            ((s.v * longueur - enroule) / (l * longueur).max(1e-3)).clamp(0.0, 1.0)
        }
        TypeVoile::Longitudinale => s.v,
    };
    (vh, lh)
}

/// Parties spatiales des ondes d'un sommet pour la toile établie `l`.
pub fn spatial(p: &ParamsToile, s: &SommetToile, l: f32) -> Spatial {
    let l = if l.is_finite() { l.clamp(0.0, 1.0) } else { 1.0 };
    let largeur = s.largeur.max(0.05);
    let (vh, lh) = place(p, s, l);
    let (x, y) = (s.u * largeur, vh * lh);
    let (k1, k2) = (TAU / 2.4, TAU / 3.1);
    let kc = TAU / (0.35 * lh).max(0.8);
    // Toile molle (faseyement, chute) : l'onde court depuis le bord tenu — de la vergue vers le bas pour une
    // voile carrée, du guindant vers la chute pour une longitudinale. `xi` : distance depuis ce bord, `eta` :
    // position en travers. Trois longueurs d'onde non multiples (1 ; 0,62 ; 0,41) et une phase qui varie en
    // travers sans régularité (deux sinus non multiples) : des poches qui courent, pas des plis de rideau.
    let (xi, long_xi, eta, large_eta) = match p.type_voile {
        TypeVoile::Carree => (y, lh, x, largeur),
        TypeVoile::Longitudinale => (x, largeur, y, lh),
    };
    let ka = TAU / (0.45 * long_xi).max(1.2);
    let n = eta / large_eta.max(0.05);
    let alpha = 1.2 * ops::sin(TAU * n / 0.73 + 0.5) + 0.7 * ops::sin(TAU * n / 0.31 + 2.1);
    let kp = TAU / (0.6 * large_eta).max(1.0);
    [
        ops::sin_cos(k1 * x + 0.6 * k2 * y),
        ops::sin_cos(1.7 * k1 * x - 1.1 * k2 * y + 1.3),
        ops::sin_cos(ka * xi + alpha),
        ops::sin_cos(kp * eta + 1.9 * xi / long_xi.max(0.05) + 0.5 * alpha),
        ops::sin_cos(kc * y + 2.0 * s.u + 0.4 * alpha),
        ops::sin_cos(0.8 * s.u),
        ops::sin_cos(ka / 0.62 * xi - 0.8 * alpha + 1.9),
        ops::sin_cos(ka / 0.41 * (0.8 * xi + 0.6 * eta) + 0.5 * alpha + 0.4),
    ]
}

/// sin(A − φ) à partir de (sin A, cos A) et (sin φ, cos φ).
fn sin_moins((sa, ca): (f32, f32), (sp, cp): (f32, f32)) -> f32 {
    sa * cp - ca * sp
}

/// sin(A + φ).
fn sin_plus((sa, ca): (f32, f32), (sp, cp): (f32, f32)) -> f32 {
    sa * cp + ca * sp
}

/// Position d'un sommet de la toile (repère du navire, avant la rotation de la vergue ou de la bôme).
pub fn position(p: &ParamsToile, s: &SommetToile, pose: &PoseToile) -> Vec3 {
    let pre = PrecalculPose::de(pose);
    position_precalculee(p, s, &pre, &spatial(p, s, pre.l))
}

/// [`position`] avec le précalcul de la pose et les parties spatiales du sommet (cache).
pub fn position_precalculee(p: &ParamsToile, s: &SommetToile, pre: &PrecalculPose, sp: &Spatial) -> Vec3 {
    let l = pre.l;
    let longueur = s.longueur.max(0.05);
    let largeur = s.largeur.max(0.05);
    let le_long = s.v * longueur;
    // 1. Rangement : décalage le long de la toile (le long de `sens_v`), écart sur la normale.
    let (mut long, mut normal, rangee) = match p.type_voile {
        TypeVoile::Carree => {
            let enroule = (1.0 - l) * longueur;
            let r = p.rayon_rouleau * (1.0 - l).sqrt();
            if le_long < enroule {
                // Dans le rouleau sous la vergue : spirale (les tours intérieurs plus serrés).
                let q = enroule - le_long;
                let rv = r * (1.0 - 0.45 * q / enroule.max(1e-3));
                let (sn, cs) = ops::sin_cos(q / r.max(0.02));
                (r + rv * cs - le_long, rv * sn, true)
            } else {
                // Toile qui pend sous le rouleau.
                (2.0 * r - enroule, 0.0, false)
            }
        }
        TypeVoile::Longitudinale => {
            // Amenée : la toile descend le long du guindant vers sa bordure et se range en plis (le guindant
            // reste sur l'étai ou le mât).
            let le = l.max(0.05);
            let pli = if l < 1.0 {
                let plis = (longueur / 0.5).clamp(6.0, 24.0).round();
                0.5 * longueur / plis * (1.0 - l).sqrt() * lisse(0.0, 0.1, s.u) * ops::sin(s.v * plis * PI)
            } else {
                0.0
            };
            (le_long * (le - 1.0), pli, false)
        }
    };
    if !rangee {
        let (vh, lh) = place(p, s, l);
        // 2. Creux : celui du modèle, à l'échelle du vent (un peu de forme même sans vent), du côté sous le vent.
        // Bords tenus (vergue, guindant, points d'écoute) ; bords libres plus vivants que le centre.
        let (tenue, bord, bord_bat, tete) = match p.type_voile {
            TypeVoile::Carree => {
                let coin = Vec2::new(s.u.min(1.0 - s.u) * largeur, (1.0 - vh) * lh).length();
                let tenue = lisse(0.0, 0.2, vh) * lisse(0.0, 1.2, coin);
                let c = (2.0 * s.u - 1.0).abs();
                // Pendant le déploiement, le haut de la toile qui pend sort du rouleau sans creux.
                let haut = lisse(0.0, 0.3, vh);
                (
                    tenue,
                    (c * c * c).max(vh * vh * vh),
                    // Toile molle : presque rien sous la vergue, le plus au bas de la toile.
                    0.1 + 0.9 * vh * vh.sqrt() * (0.75 + 0.25 * c),
                    haut + (1.0 - haut) * l * l,
                )
            }
            TypeVoile::Longitudinale => {
                let coin = Vec2::new((1.0 - s.u) * largeur, vh * lh).length();
                let tenue = lisse(0.0, 0.08, s.u)
                    * lisse(0.0, 1.0, coin)
                    * lisse(0.0, 0.12, 1.0 - vh)
                    * (0.3 + 0.7 * lisse(0.0, 0.1, vh));
                // Bord d'attaque : la toile juste derrière le guindant se soulève la première.
                let a = (1.0 - ((s.u - 0.15) / 0.2) * ((s.u - 0.15) / 0.2)).max(0.0);
                let attaque = a * a;
                let chute = s.u * s.u * s.u.sqrt();
                (
                    tenue,
                    chute.max(0.6 * attaque),
                    0.35 + 0.65 * (s.u * s.u.sqrt()).max(attaque),
                    1.0,
                )
            }
        };
        let ventre = p.creux * pre.echelle_creux * s.profil * pre.gain * pre.cote * tete;
        // 3. Vie de la toile : ondulations, faseyement, claquement, balancement d'une toile molle. Les termes
        // éteints ne coûtent rien.
        let creux_local = p.creux.min(0.18 * largeur.min(lh));
        let ph = &pre.phases;
        let ondes = sin_moins(sp[0], ph[0]) + 0.45 * sin_moins(sp[1], ph[1]);
        let mut vivant = creux_local
            * (0.02 + 0.05 * pre.tempete)
            * (0.35 + 0.65 * bord)
            * (0.3 + 0.7 * pre.plein)
            * ondes;
        if pre.faseyement > 1e-3 {
            // Trois ondes de pulsations non multiples, modulées par des poches qui glissent lentement.
            let ondes_molles = 0.6 * sin_moins(sp[2], ph[2])
                + 0.33 * sin_moins(sp[6], ph[6])
                + 0.2 * sin_moins(sp[7], ph[7]);
            let bat = ondes_molles * (0.65 + 0.35 * sin_plus(sp[3], ph[3]));
            vivant += creux_local * 0.5 * pre.faseyement * bord_bat * (1.0 + 0.5 * pre.tempete) * bat;
        }
        if pre.claque > 1e-3 {
            vivant += creux_local * 0.3 * pre.claque * sin_moins(sp[4], ph[4]);
        }
        if pre.plein < 0.999 {
            vivant += 0.035 * lh * (1.0 - pre.plein) * vh * vh * sin_plus(sp[5], ph[5]);
        }
        let vivant = vivant * tenue * pre.vie;
        let borne = 0.3 * largeur.min(lh);
        let vivant = if vivant.is_finite() {
            vivant.clamp(-borne, borne)
        } else {
            0.0
        };
        if ventre.is_finite() {
            normal += ventre;
            // Voile carrée pleine : la bordure remonte (la toile prise dans le creux tire sur ses bords).
            if p.type_voile == TypeVoile::Carree {
                long -= 0.5 * ventre * ventre / lh * vh * vh;
            }
        }
        normal += vivant;
    }
    s.plat + p.sens_v * long + s.normale * normal
}

/// Normales lissées (pondérées par l'aire des triangles) des `positions`, écrites dans `sortie`.
pub fn normales(triangles: &[[u32; 3]], positions: &[Vec3], sortie: &mut [Vec3]) {
    sortie.fill(Vec3::ZERO);
    for t in triangles {
        let [a, b, c] = t.map(|i| i as usize);
        let (Some(pa), Some(pb), Some(pc)) = (positions.get(a), positions.get(b), positions.get(c)) else {
            continue;
        };
        let n = (*pb - *pa).cross(*pc - *pa);
        for i in [a, b, c] {
            if let Some(s) = sortie.get_mut(i) {
                *s += n;
            }
        }
    }
    for n in sortie {
        *n = n.normalize_or(Vec3::Y);
    }
}

/// Entrées de [`EtatToile::avancer`], lues dans la simulation du navire.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntreeToile {
    /// Type de voile (une voile carrée tombe pour se déployer, une longitudinale se hisse).
    pub type_voile: TypeVoile,
    /// Voilure demandée, 0 à 1 ([`Barre::voilure`]).
    pub voilure: f32,
    /// Vent apparent (m/s).
    pub vent: f32,
    /// Faseyement de la simulation ([`crate::Voile::faseyement`]).
    pub faseyement: f32,
    /// Côté gonflé de la simulation ([`crate::Voile::cote`]).
    pub cote: f32,
}

/// État animé d'une voile (sur chaque maillage de voile), avancé à pas fixe.
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
pub struct EtatToile {
    /// Toile établie, 0 à 1.
    pub deploiement: f32,
    /// Vitesse du déploiement (part de la hauteur par seconde).
    pub vitesse: f32,
    /// Énergie du claquement.
    pub claque: f32,
    /// Plein lissé.
    pub plein: f32,
    /// Faseyement lissé.
    pub faseyement: f32,
    /// Côté du creux lissé, −1 à 1.
    pub cote: f32,
    /// Tempête lissée, 0 à 1.
    pub tempete: f32,
    /// Phases (voir [`PoseToile::phases`]).
    pub phases: [f32; 7],
    /// Pulsations courantes (rad/s), pour placer la pose entre deux pas fixes.
    pub pulsations: [f32; 7],
    /// Premier pas fait (la toile part de la voilure courante, sans animation au chargement).
    pub pret: bool,
}

impl EtatToile {
    /// Avance l'état de `dt` secondes. Fonction déterministe des entrées : rejouable.
    pub fn avancer(&mut self, e: &EntreeToile, dt: f32) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        let cible = if e.voilure.is_finite() {
            e.voilure.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let vent = if e.vent.is_finite() { e.vent.max(0.0) } else { 0.0 };
        let fasey_sim = if e.faseyement.is_finite() {
            e.faseyement.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cote_sim = if e.cote < 0.0 { -1.0 } else { 1.0 };
        let p_vent = 1.0 - ops::exp(-vent / 5.0);
        if !self.pret {
            *self = Self {
                deploiement: cible,
                plein: p_vent * (1.0 - fasey_sim) * if cible > 0.02 { 1.0 } else { 0.0 },
                cote: cote_sim,
                tempete: ((vent - 10.0) / 14.0).clamp(0.0, 1.0),
                pret: true,
                ..default()
            };
        }

        // 1. Déploiement. La pesanteur fait tomber une voile carrée qu'on largue et une longitudinale qu'on
        // amène ; l'équipage remonte l'une et hisse l'autre.
        let chute = if e.type_voile == TypeVoile::Carree {
            1.0
        } else {
            -1.0
        };
        let ecart = cible - self.deploiement;
        let mut manoeuvre = false;
        if ecart * chute > 1e-5 || (ecart.abs() <= 1e-5 && self.vitesse * chute < -1e-3) {
            self.vitesse =
                (self.vitesse + chute * CHUTE_ACCEL * dt).clamp(-CHUTE_VITESSE_MAX, CHUTE_VITESSE_MAX);
            self.deploiement += self.vitesse * dt;
            if (cible - self.deploiement) * chute <= 0.0 && self.vitesse * chute > 0.0 {
                // Les écoutes (ou la bôme) arrêtent la toile : rebond et claquement.
                let choc = self.vitesse.abs();
                self.deploiement = cible;
                if choc > 0.08 {
                    self.vitesse = -self.vitesse * REBOND;
                    self.claque = (self.claque + 0.9 * choc).min(1.5);
                } else {
                    self.vitesse = 0.0;
                }
            }
        } else if ecart.abs() > 1e-5 {
            manoeuvre = true;
            let voulue = ecart.signum() * EQUIPAGE_VITESSE.min((2.0 * EQUIPAGE_ACCEL * ecart.abs()).sqrt());
            self.vitesse += (voulue - self.vitesse).clamp(-EQUIPAGE_ACCEL * dt, EQUIPAGE_ACCEL * dt);
            self.deploiement += self.vitesse * dt;
            if (cible - self.deploiement) * ecart.signum() <= 0.0 {
                self.deploiement = cible;
                self.vitesse = 0.0;
                // Voile hissée : la drisse tourne au taquet, la toile se tend d'un coup.
                if e.type_voile == TypeVoile::Longitudinale && ecart > 0.0 {
                    self.claque = (self.claque + 0.4).min(1.5);
                }
            }
        } else {
            self.vitesse = 0.0;
        }
        self.deploiement = self.deploiement.clamp(0.0, 1.0);

        // 2. Plein, faseyement, côté : la voile se gonfle une fois établie et immobile.
        let etablie = if cible > 0.02 {
            lisse(0.75, 1.0, self.deploiement / cible) * (1.0 - (self.vitesse.abs() * 3.0).min(1.0))
        } else {
            0.0
        };
        let but_plein = p_vent * (1.0 - fasey_sim) * etablie;
        let tau = if but_plein > self.plein { 0.8 } else { 0.4 };
        self.plein += (but_plein - self.plein) * (1.0 - ops::exp(-dt / tau));
        let vent_utile = lisse(0.5, 4.0, vent);
        let agitee = (self.vitesse.abs() * 1.5).min(1.0) * 0.8;
        let but_fasey = (fasey_sim * etablie * vent_utile).max(agitee).max(if manoeuvre {
            0.35 * vent_utile
        } else {
            0.0
        });
        self.faseyement += (but_fasey - self.faseyement) * (1.0 - ops::exp(-dt / 0.25));
        let avant = self.cote;
        self.cote += (cote_sim - self.cote).clamp(-3.0 * dt, 3.0 * dt);
        if (avant < 0.0) != (self.cote < 0.0) {
            // La voile passe d'un bord à l'autre : elle claque.
            self.claque = (self.claque + 0.5 * self.plein.max(0.2)).min(1.5);
        }
        self.tempete += (((vent - 10.0) / 14.0).clamp(0.0, 1.0) - self.tempete) * (1.0 - ops::exp(-dt));
        self.claque *= ops::exp(-dt / 0.8);

        // 3. Phases : la toile bat plus vite quand le vent forcit.
        self.pulsations = [
            1.6 + 0.22 * vent,
            9.0 + 0.45 * vent,
            8.0,
            0.9 + 0.05 * vent,
            2.3,
            5.7 + 0.29 * vent,
            13.3 + 0.61 * vent,
        ];
        for (ph, w) in self.phases.iter_mut().zip(self.pulsations) {
            *ph = (*ph + w * dt).rem_euclid(TAU);
        }
    }

    /// Pose à afficher, `avance` secondes après le dernier pas fixe (image entre deux pas).
    pub fn pose(&self, avance: f32) -> PoseToile {
        let avance = if avance.is_finite() {
            avance.clamp(0.0, 0.1)
        } else {
            0.0
        };
        let mut phases = self.phases;
        for (ph, w) in phases.iter_mut().zip(self.pulsations) {
            *ph = (*ph + w * avance).rem_euclid(TAU);
        }
        PoseToile {
            deploiement: (self.deploiement + self.vitesse * avance).clamp(0.0, 1.0),
            plein: self.plein,
            faseyement: self.faseyement,
            claque: self.claque,
            cote: self.cote,
            tempete: self.tempete,
            phases,
        }
    }
}

/// Toile d'un maillage de voile : mesures, maillage propre (copié par navire) et tampons réutilisés.
#[derive(Component, Debug, Clone)]
pub struct ToileVoile {
    /// Mesures de la voile.
    pub params: ParamsToile,
    /// Sommets de ce maillage (même ordre que le maillage).
    pub sommets: Vec<SommetToile>,
    /// Repère du navire → repère du maillage (voile au repos).
    pub vers_maillage: Affine3A,
    /// Maillage propre à cette voile.
    pub maillage: Handle<Mesh>,
    /// Triangles (indices des sommets), pour les normales.
    pub triangles: Vec<[u32; 3]>,
    positions: Vec<Vec3>,
    normales: Vec<Vec3>,
    /// Parties spatiales des ondes, valables pour la toile établie `l_spatial`.
    spatial: Vec<Spatial>,
    l_spatial: f32,
    /// La voile ferlée est déjà écrite : rien ne bouge tant qu'elle reste ferlée.
    figee: bool,
    /// Les positions ont été écrites au moins une fois.
    ecrite: bool,
}

impl ToileVoile {
    /// Toile d'un maillage.
    pub fn nouvelle(
        params: ParamsToile,
        sommets: Vec<SommetToile>,
        vers_maillage: Affine3A,
        maillage: Handle<Mesh>,
        triangles: Vec<[u32; 3]>,
    ) -> Self {
        let n = sommets.len();
        Self {
            params,
            sommets,
            vers_maillage,
            maillage,
            triangles,
            positions: vec![Vec3::ZERO; n],
            normales: vec![Vec3::Y; n],
            spatial: vec![[(0.0, 1.0); 8]; n],
            l_spatial: f32::NAN,
            figee: false,
            ecrite: false,
        }
    }

    /// Position courante du sommet `i` (repère du maillage), une fois la toile écrite.
    pub fn position(&self, i: usize) -> Option<Vec3> {
        if self.ecrite {
            self.positions.get(i).copied()
        } else {
            None
        }
    }
}

/// Coût CPU de la toile (moyenne glissante) : déformation, normales et écriture des maillages. L'envoi des
/// sommets au GPU (rendu) n'est pas compris.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct CoutToiles {
    /// Par maillage de voile animé (µs).
    pub par_voile_us: f32,
    /// Toutes voiles (µs par image).
    pub total_us: f32,
    /// Maillages de voile animés à la dernière image.
    pub voiles: u32,
}

/// Avance l'état des toiles (pas fixe), d'après la simulation du navire.
pub(crate) fn avancer_toiles(
    temps: Res<Time>,
    navires: Query<(&Navire, &Barre, &EtatNavigation)>,
    mut toiles: Query<(&VoileRendu, &mut EtatToile)>,
) {
    let dt = temps.delta_secs();
    for (r, mut etat) in &mut toiles {
        let Ok((navire, barre, nav)) = navires.get(r.navire) else {
            continue;
        };
        let Some(v) = navire.voiles.get(r.index) else {
            continue;
        };
        etat.avancer(
            &EntreeToile {
                type_voile: r.type_voile,
                voilure: barre.voilure,
                vent: nav.vent_apparent.length(),
                faseyement: v.faseyement,
                cote: v.cote,
            },
            dt,
        );
    }
}

/// Replace les sommets et les normales de chaque voile (chaque image, entre deux pas fixes).
pub(crate) fn deformer_toiles(
    fixe: Res<Time<Fixed>>,
    mut toiles: Query<(&mut ToileVoile, &EtatToile)>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut cout: ResMut<CoutToiles>,
) {
    let debut = Instant::now();
    let avance = fixe.overstep().as_secs_f32();
    let mut animees = 0u32;
    for (mut toile, etat) in &mut toiles {
        if !etat.pret {
            continue;
        }
        let ferlee = etat.deploiement <= 0.0 && etat.vitesse == 0.0 && etat.claque < 1e-3;
        if ferlee && toile.figee {
            continue;
        }
        let pre = PrecalculPose::de(&etat.pose(avance));
        let t = &mut *toile;
        // Voilure immobile : les parties spatiales des ondes sont recalculées une fois puis relues.
        let mut cache = (pre.l - t.l_spatial).abs() < 1e-5;
        if !cache && etat.vitesse == 0.0 {
            for (c, s) in t.spatial.iter_mut().zip(&t.sommets) {
                *c = spatial(&t.params, s, pre.l);
            }
            t.l_spatial = pre.l;
            cache = true;
        }
        for ((sortie, s), c) in t.positions.iter_mut().zip(&t.sommets).zip(&t.spatial) {
            let local = if cache {
                position_precalculee(&t.params, s, &pre, c)
            } else {
                position_precalculee(&t.params, s, &pre, &spatial(&t.params, s, pre.l))
            };
            *sortie = t.vers_maillage.transform_point3(local);
        }
        normales(&t.triangles, &t.positions, &mut t.normales);
        let Some(mut mesh) = maillages.get_mut(&t.maillage) else {
            continue;
        };
        if let Ok(VertexAttributeValues::Float32x3(p)) = mesh.try_attribute_mut(Mesh::ATTRIBUTE_POSITION)
            && p.len() == t.positions.len()
        {
            for (d, s) in p.iter_mut().zip(&t.positions) {
                *d = s.to_array();
            }
        }
        if let Ok(VertexAttributeValues::Float32x3(n)) = mesh.try_attribute_mut(Mesh::ATTRIBUTE_NORMAL)
            && n.len() == t.normales.len()
        {
            for (d, s) in n.iter_mut().zip(&t.normales) {
                *d = s.to_array();
            }
        }
        t.figee = ferlee;
        t.ecrite = true;
        animees += 1;
    }
    let total = debut.elapsed().as_secs_f32() * 1e6;
    if animees > 0 {
        let par_voile = total / animees as f32;
        let k = if cout.voiles == 0 { 1.0 } else { 0.05 };
        cout.par_voile_us += (par_voile - cout.par_voile_us) * k;
        cout.total_us += (total - cout.total_us) * k;
    }
    cout.voiles = animees;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Grille de voile carrée 8 × 6 m (z de −4 à 4, y de 10 à 4), creux du modèle `creux` vers +X.
    fn grille_carree(creux: f32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
        let (nu, nv) = (9u32, 7u32);
        let mut points = Vec::new();
        for j in 0..nv {
            for i in 0..nu {
                let (u, v) = (i as f32 / (nu - 1) as f32, j as f32 / (nv - 1) as f32);
                let x = creux * ops::sin(PI * u) * ops::sin(0.8 * PI * v);
                points.push(Vec3::new(x, 10.0 - 6.0 * v, -4.0 + 8.0 * u));
            }
        }
        let mut triangles = Vec::new();
        for j in 0..nv - 1 {
            for i in 0..nu - 1 {
                let a = j * nu + i;
                triangles.push([a, a + 1, a + nu]);
                triangles.push([a + 1, a + nu + 1, a + nu]);
            }
        }
        (points, triangles)
    }

    fn pleine() -> PoseToile {
        PoseToile {
            deploiement: 1.0,
            plein: 1.0,
            cote: 1.0,
            ..default()
        }
    }

    #[test]
    fn mesure_d_une_voile_carree() {
        let (points, _) = grille_carree(1.0);
        let (p, s) = analyser(TypeVoile::Carree, &points).expect("voile");
        assert!((p.creux - 1.0).abs() < 0.05, "creux du modèle {}", p.creux);
        // Haut à gauche : vergue, bâbord ; bas à droite : bordure, tribord.
        assert!(s[0].u < 1e-4 && s[0].v < 1e-4, "{:?}", s[0]);
        let dernier = s[s.len() - 1];
        assert!(dernier.u > 0.999 && dernier.v > 0.999, "{dernier:?}");
        assert!((s[0].largeur - 8.0).abs() < 1e-3 && (s[0].longueur - 6.0).abs() < 1e-3);
        // Le plat est sur la corde (x = 0), la normale vers +X.
        assert!(s.iter().all(|s| s.plat.x.abs() < 1e-4 && s.normale.x > 0.999));
    }

    #[test]
    fn pleine_la_voile_retrouve_son_modele() {
        let (points, _) = grille_carree(1.0);
        let (p, s) = analyser(TypeVoile::Carree, &points).expect("voile");
        // Pleine, sans vie (phases nulles, pas de tempête) : à quelques cm près le modèle, sauf la tête tenue
        // droite par la vergue et la bordure qui remonte un peu.
        for (q, s) in points.iter().zip(&s) {
            if s.v > 0.15 && s.v < 0.85 {
                let r = position(&p, s, &pleine());
                assert!((r.x - q.x).abs() < 0.165, "{q} → {r}");
            }
        }
    }

    #[test]
    fn le_creux_suit_le_cote_sous_le_vent() {
        let (points, _) = grille_carree(1.0);
        let (p, s) = analyser(TypeVoile::Carree, &points).expect("voile");
        let centre = s
            .iter()
            .min_by(|a, b| {
                let d = |s: &&SommetToile| (s.u - 0.5).abs() + (s.v - 0.6).abs();
                d(a).total_cmp(&d(b))
            })
            .expect("centre");
        let tribord = position(&p, centre, &pleine());
        let babord = position(
            &p,
            centre,
            &PoseToile {
                cote: -1.0,
                ..pleine()
            },
        );
        assert!(tribord.x > 0.6 && babord.x < -0.6, "{tribord} {babord}");
    }

    #[test]
    fn un_modele_gonfle_de_l_autre_cote_suit_aussi_le_vent() {
        let (points, _) = grille_carree(-1.0);
        let (p, s) = analyser(TypeVoile::Carree, &points).expect("voile");
        assert!(s.iter().all(|s| s.profil >= -1e-4));
        let milieu = s
            .iter()
            .max_by(|a, b| a.profil.total_cmp(&b.profil))
            .expect("milieu");
        assert!(position(&p, milieu, &pleine()).x > 0.6);
    }

    #[test]
    fn toile_molle_plus_ample_en_bas_que_sous_la_vergue() {
        let (points, _) = grille_carree(1.0);
        let (p, s) = analyser(TypeVoile::Carree, &points).expect("voile");
        let pres = |v: f32| {
            s.iter()
                .min_by(|a, b| {
                    let d = |s: &&SommetToile| (s.u - 0.5).abs() + (s.v - v).abs();
                    d(a).total_cmp(&d(b))
                })
                .expect("sommet")
        };
        let (haut, bas) = (pres(0.34), pres(0.83));
        let pulsations = [2.9, 11.7, 8.0, 1.2, 2.3, 7.4, 17.0];
        let ecart = |s: &SommetToile| {
            let mut somme = 0.0;
            for k in 0..60 {
                let t = k as f32 * 0.041;
                let pose = PoseToile {
                    deploiement: 1.0,
                    faseyement: 1.0,
                    cote: 1.0,
                    phases: pulsations.map(|w| (w * t).rem_euclid(TAU)),
                    ..default()
                };
                let repos = position(
                    &p,
                    s,
                    &PoseToile {
                        faseyement: 0.0,
                        ..pose
                    },
                );
                somme += (position(&p, s, &pose).x - repos.x).abs();
            }
            somme / 60.0
        };
        let (e_haut, e_bas) = (ecart(haut), ecart(bas));
        assert!(e_bas > 1.8 * e_haut && e_bas > 0.02, "haut {e_haut} bas {e_bas}");
    }

    #[test]
    fn vergue_et_points_d_ecoute_tenus_meme_en_tempete() {
        let (points, _) = grille_carree(1.0);
        let (p, s) = analyser(TypeVoile::Carree, &points).expect("voile");
        let furieuse = PoseToile {
            deploiement: 1.0,
            plein: 1.0,
            faseyement: 1.0,
            claque: 1.5,
            cote: -1.0,
            tempete: 1.0,
            phases: [0.7, 1.9, 2.3, 4.0, 5.5, 3.1, 0.4],
        };
        for s in &s {
            let r = position(&p, s, &furieuse);
            let coin = s.v > 0.999 && (s.u < 1e-3 || s.u > 0.999);
            if s.v < 1e-3 || coin {
                assert!(r.distance(s.plat) < 1e-3, "{s:?} → {r}");
            }
        }
    }

    #[test]
    fn ferlee_la_toile_tient_dans_un_rouleau_sous_la_vergue() {
        let (points, _) = grille_carree(1.0);
        let (p, s) = analyser(TypeVoile::Carree, &points).expect("voile");
        let ferlee = PoseToile {
            deploiement: 0.0,
            plein: 0.0,
            cote: 1.0,
            ..default()
        };
        for s in &s {
            let r = position(&p, s, &ferlee);
            assert!(
                r.y >= 10.0 - 2.0 * p.rayon_rouleau - 1e-3 && r.y <= 10.0 + 1e-3,
                "{r}"
            );
            assert!(r.x.abs() <= p.rayon_rouleau + 1e-3, "{r}");
        }
    }

    #[test]
    fn amenee_une_voile_longitudinale_tombe_sur_sa_bordure() {
        // Voile aurique 5 m de corde × 8 m, guindant sur le mât en x = 0.
        let mut points = Vec::new();
        for j in 0..9 {
            for i in 0..6 {
                points.push(Vec3::new(-(i as f32), 2.0 + j as f32, 0.0));
            }
        }
        let (p, s) = analyser(TypeVoile::Longitudinale, &points).expect("voile");
        assert!(p.sens_v.y > 0.99, "{:?}", p.sens_v);
        let amenee = PoseToile {
            deploiement: 0.0,
            cote: 1.0,
            ..default()
        };
        for s in &s {
            let r = position(&p, s, &amenee);
            assert!(r.y <= 2.0 + 0.05 * 8.0 + 1e-3, "{r}");
        }
    }

    #[test]
    fn amene_un_foc_descend_le_long_de_son_etai() {
        // Foc triangulaire : amure (0, 2), tête (−4, 10) (étai incliné), point d'écoute (−5, 2).
        let (amure, tete, ecoute) = (
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(-4.0, 10.0, 0.0),
            Vec3::new(-5.0, 2.0, 0.0),
        );
        let mut points = Vec::new();
        for i in 0..=8 {
            for j in 0..=(8 - i) {
                let (a, b) = (i as f32 / 8.0, j as f32 / 8.0);
                points.push(amure + a * (tete - amure) + b * (ecoute - amure));
            }
        }
        let (p, s) = analyser(TypeVoile::Longitudinale, &points).expect("foc");
        assert!(
            (p.sens_v - (tete - amure).normalize()).length() < 1e-3,
            "{:?}",
            p.sens_v
        );
        let amene = PoseToile {
            deploiement: 0.0,
            cote: 1.0,
            ..default()
        };
        for (q, s) in points.iter().zip(&s) {
            let r = position(&p, s, &amene);
            assert!(r.y <= 2.0 + 0.05 * 8.0 + 1e-3, "{q} → {r}");
        }
        // Établi : la tête reste en tête.
        let haut = s.iter().max_by(|a, b| a.v.total_cmp(&b.v)).expect("tête");
        assert!(position(&p, haut, &pleine()).distance(tete) < 0.05);
    }

    fn entree(type_voile: TypeVoile, voilure: f32) -> EntreeToile {
        EntreeToile {
            type_voile,
            voilure,
            vent: 10.0,
            faseyement: 0.0,
            cote: 1.0,
        }
    }

    #[test]
    fn larguee_la_voile_tombe_claque_puis_se_gonfle() {
        let dt = 1.0 / 64.0;
        let mut e = EtatToile::default();
        e.avancer(&entree(TypeVoile::Carree, 0.0), dt);
        assert_eq!(e.deploiement, 0.0);
        let (mut arrivee, mut plein_a_l_arrivee, mut claque_max) = (None, 0.0, 0.0f32);
        for k in 1..=(4 * 64) {
            e.avancer(&entree(TypeVoile::Carree, 1.0), dt);
            claque_max = claque_max.max(e.claque);
            if arrivee.is_none() && e.deploiement >= 0.999 {
                arrivee = Some(k as f32 * dt);
                plein_a_l_arrivee = e.plein;
            }
        }
        let arrivee = arrivee.expect("la toile arrive en bas");
        assert!((0.8..=1.8).contains(&arrivee), "chute en {arrivee} s");
        assert!(claque_max > 0.5, "claque {claque_max}");
        assert!(
            plein_a_l_arrivee < 0.2,
            "déjà pleine en tombant : {plein_a_l_arrivee}"
        );
        // 4 s après le largage : pleine (but : 1 − e^−2 ≈ 0,86).
        assert!(e.plein > 0.75, "{}", e.plein);
        assert!(e.deploiement > 0.999 && e.vitesse == 0.0);
    }

    #[test]
    fn ferlee_l_equipage_remonte_la_toile_en_deux_ou_trois_secondes() {
        let dt = 1.0 / 64.0;
        // Voile carrée : ferler (remonter) ; longitudinale : hisser depuis amenée.
        for (type_voile, depart, cible) in [
            (TypeVoile::Carree, 1.0, 0.0),
            (TypeVoile::Longitudinale, 0.0, 1.0),
        ] {
            let mut e = EtatToile::default();
            e.avancer(&entree(type_voile, depart), dt);
            let mut t = 0.0;
            while (e.deploiement - cible).abs() > 1e-4 && t < 10.0 {
                e.avancer(&entree(type_voile, cible), dt);
                t += dt;
            }
            assert!((1.5..=3.5).contains(&t), "{type_voile:?} : {t} s");
        }
    }

    #[test]
    fn meme_suite_d_entrees_meme_toile() {
        let rejouer = || {
            let mut e = EtatToile::default();
            for k in 0..500 {
                let t = k as f32 / 64.0;
                e.avancer(
                    &EntreeToile {
                        type_voile: TypeVoile::Carree,
                        voilure: if t < 1.0 { 0.0 } else { 1.0 },
                        vent: 8.0 + 4.0 * ops::sin(t),
                        faseyement: (ops::sin(0.7 * t) * 0.5 + 0.5).clamp(0.0, 1.0),
                        cote: if t < 4.0 { 1.0 } else { -1.0 },
                    },
                    1.0 / 64.0,
                );
            }
            e
        };
        assert_eq!(rejouer(), rejouer());
    }

    #[test]
    fn aucune_valeur_folle() {
        let mut e = EtatToile::default();
        for v in [f32::NAN, f32::INFINITY, -3.0, 0.5] {
            e.avancer(
                &EntreeToile {
                    type_voile: TypeVoile::Carree,
                    voilure: v,
                    vent: v,
                    faseyement: v,
                    cote: v,
                },
                v,
            );
            let pose = e.pose(v);
            assert!(pose.deploiement.is_finite() && pose.plein.is_finite() && pose.claque.is_finite());
        }
        let p = ParamsToile {
            type_voile: TypeVoile::Carree,
            creux: 0.5,
            sens_v: Vec3::NEG_Y,
            rayon_rouleau: 0.1,
        };
        let s = SommetToile::default();
        for l in [0.0, 0.5, 1.0, f32::NAN] {
            let pose = PoseToile {
                deploiement: l,
                cote: f32::NAN,
                ..default()
            };
            assert!(position(&p, &s, &pose).is_finite(), "{l}");
        }
        assert!(analyser(TypeVoile::Carree, &[Vec3::ZERO; 4]).is_none());
    }

    #[test]
    fn normales_d_une_grille_plate() {
        let (points, triangles) = grille_carree(0.0);
        let mut n = vec![Vec3::ZERO; points.len()];
        normales(&triangles, &points, &mut n);
        let premiere = n[0];
        assert!(premiere.x.abs() > 0.999, "{premiere}");
        assert!(n.iter().all(|m| m.distance(premiere) < 1e-4));
    }
}

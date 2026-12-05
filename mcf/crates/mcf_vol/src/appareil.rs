//! Hélicoptère : assemblage d'effecteurs (rotor principal, rotor de queue, cellule, patins) sur le corps rigide,
//! turbine et gouverneur, aides au pilotage. Simulation sans ECS : [`Appareil::avancer`].

use std::sync::Arc;

use bevy::math::ops::FloatPow;
use bevy::math::{Quat, Vec2, Vec3};
use bevy::prelude::Component;
use mcf_vehicule::Sol;

use crate::aides::{EtatAides, NiveauAide, assiette, repere_cap};
use crate::atmosphere::{G, densite};
use crate::corps::{Corps, Efforts};
use crate::fiche::{FicheVol, POINTS_MAX};
use crate::rotor::{EntreeRotor, SortieRotor, calculer, effet_de_sol, pas_pour_poussee};

/// Sous-pas maximal de la simulation (s).
pub const SOUS_PAS_MAX: f32 = 0.002;
/// Nombre maximal de sous-pas par appel (un pas plus long est tronqué : la simulation ralentit, elle ne diverge pas).
pub const SOUS_PAS_NOMBRE_MAX: u32 = 32;
/// Couple du frein rotor à fond (N·m).
const COUPLE_FREIN: f32 = 3_000.0;
/// Marge du lancer de rayon des patins au-dessus du point de contact (m).
const MARGE_PATIN: f32 = 0.5;

/// Commandes du pilote, bornées (le serveur les reborne avec [`CommandesVol::bornees`]).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct CommandesVol {
    /// Collectif, de 0 (en bas) à 1. Niveau assisté : 0,5 = altitude tenue, 1 = montée maxi, 0 = descente maxi.
    pub collectif: f32,
    /// Cyclique : x = roulis (droite +), y = tangage (avant + = nez en bas), chacun de −1 à 1.
    pub cyclique: Vec2,
    /// Palonnier, de −1 (nez à gauche) à 1 (nez à droite).
    pub palonnier: f32,
    /// Turbine en marche.
    pub turbine: bool,
    /// Frein rotor, de 0 à 1.
    pub frein_rotor: f32,
}

impl Default for CommandesVol {
    fn default() -> Self {
        Self {
            collectif: 0.5,
            cyclique: Vec2::ZERO,
            palonnier: 0.0,
            turbine: true,
            frein_rotor: 0.0,
        }
    }
}

impl CommandesVol {
    /// Commandes bornées ; une valeur non finie prend sa valeur neutre.
    pub fn bornees(self) -> Self {
        let b = |v: f32, lo: f32, hi: f32, neutre: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { neutre }
        };
        Self {
            collectif: b(self.collectif, 0.0, 1.0, 0.5),
            cyclique: Vec2::new(
                b(self.cyclique.x, -1.0, 1.0, 0.0),
                b(self.cyclique.y, -1.0, 1.0, 0.0),
            ),
            palonnier: b(self.palonnier, -1.0, 1.0, 0.0),
            turbine: self.turbine,
            frein_rotor: b(self.frein_rotor, 0.0, 1.0, 0.0),
        }
    }
}

/// Positions effectives des commandes après les aides (ce que voient les rotors).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pilotage {
    /// Collectif effectif (0 à 1).
    pub collectif: f32,
    /// Cyclique effectif (−1 à 1).
    pub cyclique: Vec2,
    /// Palonnier effectif (−1 à 1).
    pub palonnier: f32,
}

/// Valeurs lues après le dernier sous-pas (tableau de bord, son, tests).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Mesures {
    /// Commandes effectives.
    pub pilotage: Pilotage,
    /// Rotor principal.
    pub rotor: SortieRotor,
    /// Rotor de queue.
    pub queue: SortieRotor,
    /// Puissance fournie par la turbine (W, arbre).
    pub puissance_turbine_w: f32,
    /// Gain de l'effet de sol sur le rotor principal.
    pub facteur_sol: f32,
    /// Hauteur du moyeu au-dessus du sol (m), si le sol est à moins de 4 R.
    pub hauteur_moyeu_m: Option<f32>,
    /// Vitesse air (m/s).
    pub vitesse_air_m_s: f32,
    /// Points de contact au sol.
    pub contacts: u32,
}

/// État complet d'un appareil simulé.
#[derive(Debug, Clone)]
pub struct Appareil {
    /// Fiche validée.
    pub fiche: Arc<FicheVol>,
    /// Masse actuelle (kg).
    pub masse: f32,
    /// Corps rigide (centre de gravité).
    pub corps: Corps,
    /// Régime du rotor principal (rad/s).
    pub omega_rotor: f32,
    /// Inclinaison du disque (x = roulis droite, y = tangage avant ; rad).
    pub disque: Vec2,
    /// Vent (monde, m/s).
    pub vent: Vec3,
    /// Régulateurs des aides.
    pub aides: EtatAides,
    /// Mesures du dernier sous-pas.
    pub mesures: Mesures,
    /// États non finis rattrapés (l'appareil est remis à l'état sûr précédent).
    pub incidents: u32,
    regime_cible: f32,
    ancres: [Option<Vec3>; POINTS_MAX],
}

impl Appareil {
    /// Appareil posé à `origine` (origine du modèle : sous le rotor, au niveau des patins), orientation `rotation`.
    /// `rotor_lance` : rotor déjà au régime nominal (sinon arrêté ; la turbine le lance en `demarrage_s`).
    pub fn nouveau(fiche: Arc<FicheVol>, origine: Vec3, rotation: Quat, rotor_lance: bool) -> Self {
        let cg = Vec3::from(fiche.centre_gravite_m);
        let omega = if rotor_lance { fiche.omega_nominal() } else { 0.0 };
        Self {
            masse: fiche.masse_kg,
            corps: Corps {
                position: origine + rotation * cg,
                rotation,
                vitesse: Vec3::ZERO,
                omega: Vec3::ZERO,
            },
            omega_rotor: omega,
            disque: Vec2::ZERO,
            vent: Vec3::ZERO,
            aides: EtatAides::default(),
            mesures: Mesures::default(),
            incidents: 0,
            regime_cible: omega,
            ancres: [None; POINTS_MAX],
            fiche,
        }
    }

    /// Origine du modèle (monde) : sert au `Transform` du rendu.
    pub fn origine(&self) -> Vec3 {
        self.corps.position - self.corps.rotation * Vec3::from(self.fiche.centre_gravite_m)
    }

    /// Change la masse, bornée entre la moitié de la masse de la fiche et la masse maximale de la fiche.
    pub fn regler_masse(&mut self, masse: f32) {
        if masse.is_finite() {
            self.masse = masse.clamp(self.fiche.masse_kg * 0.5, self.fiche.masse_max_kg);
        }
    }

    /// Régime du rotor principal rapporté au régime nominal.
    pub fn regime_relatif(&self) -> f32 {
        self.omega_rotor / self.fiche.omega_nominal()
    }

    /// Avance de `dt` secondes (sous-pas ≤ 2 ms). Un état non fini est rattrapé : retour à l'état du sous-pas
    /// précédent, vitesses annulées, [`Appareil::incidents`] incrémenté.
    pub fn avancer(&mut self, dt: f32, commandes: CommandesVol, niveau: NiveauAide, sol: &dyn Sol) {
        if !(dt.is_finite() && dt > 0.0) {
            return;
        }
        let commandes = commandes.bornees();
        let n = ((dt / SOUS_PAS_MAX).ceil() as u32).clamp(1, SOUS_PAS_NOMBRE_MAX);
        let h = (dt / n as f32).min(SOUS_PAS_MAX);
        for _ in 0..n {
            let sur = (self.corps, self.omega_rotor, self.disque, self.aides, self.ancres);
            self.sous_pas(h, &commandes, niveau, sol);
            if !(self.corps.est_fini() && self.omega_rotor.is_finite() && self.disque.is_finite()) {
                (self.corps, self.omega_rotor, self.disque, self.aides, self.ancres) = sur;
                self.corps.vitesse = Vec3::ZERO;
                self.corps.omega = Vec3::ZERO;
                self.incidents += 1;
                return;
            }
        }
    }

    fn sous_pas(&mut self, h: f32, cmd: &CommandesVol, niveau: NiveauAide, sol: &dyn Sol) {
        let f = Arc::clone(&self.fiche);
        let rot = self.corps.rotation;
        let inv = rot.inverse();
        let cg = Vec3::from(f.centre_gravite_m);
        let s = f.rotor.sens.signe();
        let rho = densite(self.corps.position.y);
        let omega_nom = f.omega_nominal();
        let omega_eff = self.omega_rotor.max(1.0);
        let r = f.rotor.rayon_m;

        // Conditions du rotor principal : axe du disque incliné par le cyclique, vitesse de l'air au moyeu.
        let moyeu = Vec3::from(f.rotor.centre_m) - cg;
        let hauteur = sol
            .lancer(self.corps.point(moyeu), Vec3::NEG_Y, 4.0 * r)
            .map(|c| c.distance);
        let facteur_sol = effet_de_sol(hauteur.unwrap_or(f32::INFINITY), r);
        let axe = Quat::from_rotation_x(-self.disque.y) * Quat::from_rotation_z(-self.disque.x) * Vec3::Y;
        let v_moyeu = inv * (self.corps.vitesse_point(moyeu) - self.vent);
        let v_axe = v_moyeu.dot(axe);
        let base = EntreeRotor {
            rho,
            rayon: r,
            omega: self.omega_rotor,
            solidite: f.solidite_rotor(),
            pas: 0.0,
            v_axe,
            v_plan: (v_moyeu - axe * v_axe).length(),
            facteur_sol,
        };
        // Rotor de queue : poussée selon +X (rotor anti-horaire) ou −X, à l'arrière.
        let q = &f.rotor_queue;
        let bras_queue = Vec3::from(q.centre_m) - cg;
        let axe_queue = Vec3::X * s;
        let v_queue = inv * (self.corps.vitesse_point(bras_queue) - self.vent);
        let vq_axe = v_queue.dot(axe_queue);
        let base_queue = EntreeRotor {
            rho,
            rayon: q.rayon_m,
            omega: self.omega_rotor * q.rapport_regime,
            solidite: f.solidite_queue(),
            pas: 0.0,
            v_axe: vq_axe,
            v_plan: (v_queue - axe_queue * vq_axe).length(),
            facteur_sol: 1.0,
        };

        let p = self.piloter(cmd, niveau, h, &base, &base_queue, bras_queue.z, omega_eff);

        // Disque : suit le cyclique avec un retard du 1er ordre.
        let cible = p.cyclique * f.rotor.cyclique_max_deg.to_radians();
        self.disque += (cible - self.disque) * (h / f.rotor.retard_cyclique_s).min(1.0);

        let mut efforts = Efforts {
            force: Vec3::NEG_Y * G * self.masse,
            moment: Vec3::ZERO,
        };

        // Rotor principal : poussée au moyeu, moment de moyeu, couple de réaction sur la cellule.
        let pas = f.rotor.pas_min_deg + (f.rotor.pas_max_deg - f.rotor.pas_min_deg) * p.collectif;
        let principal = calculer(&EntreeRotor {
            pas: pas.to_radians(),
            ..base
        });
        efforts.ajouter_corps(rot, moyeu, axe * principal.poussee);
        let raideur = f.rotor.raideur_moyeu_n_m_rad * (self.omega_rotor / omega_nom).squared();
        efforts.moment += Vec3::new(-raideur * self.disque.y, 0.0, -raideur * self.disque.x);
        efforts.moment += Vec3::Y * (-s * principal.puissance / omega_eff);

        // Rotor de queue.
        let pas_queue = q.pas_neutre_deg - s * p.palonnier * q.pas_amplitude_deg;
        let queue = calculer(&EntreeRotor {
            pas: pas_queue.to_radians(),
            ..base_queue
        });
        efforts.ajouter_corps(rot, bras_queue, axe_queue * queue.poussee);

        // Cellule : traînée par axe (côté à la dérive, dessus au stabilisateur), amortissement angulaire.
        let fu = &f.fuselage;
        let v_air = inv * (self.corps.vitesse - self.vent);
        let traine = -0.5 * rho * Vec3::from(fu.surfaces_m2) * v_air * v_air.abs();
        efforts.ajouter_corps(rot, Vec3::from(fu.centre_lateral_m) - cg, Vec3::X * traine.x);
        efforts.ajouter_corps(rot, Vec3::from(fu.centre_vertical_m) - cg, Vec3::Y * traine.y);
        efforts.ajouter_corps(rot, Vec3::ZERO, Vec3::Z * traine.z);
        efforts.moment -= Vec3::from(f.rotor.amortissement_n_m_s_rad) * self.corps.omega;

        // Patins : ressort-amortisseur normal, frottement avec adhérence (ancre élastique, glissement au-delà de μN).
        let pa = &f.patins;
        let mut contacts = 0;
        for (i, point) in pa.points_m.iter().enumerate() {
            let bras = Vec3::from(*point) - cg;
            let pos = self.corps.point(bras);
            let contact = sol
                .lancer(pos + Vec3::Y * MARGE_PATIN, Vec3::NEG_Y, 2.0 * MARGE_PATIN)
                .filter(|c| c.distance < MARGE_PATIN);
            let Some(c) = contact else {
                self.ancres[i] = None;
                continue;
            };
            let n = c.normale;
            let enfoncement = (MARGE_PATIN - c.distance) * n.y;
            let v = self.corps.vitesse_point(bras);
            let vn = v.dot(n);
            let normale = (pa.raideur_n_m * enfoncement - pa.amortissement_n_s_m * vn).max(0.0);
            let ancre = *self.ancres[i].get_or_insert(pos);
            let ecart = pos - ancre;
            let ecart = ecart - n * ecart.dot(n);
            let vt = v - n * vn;
            let mut tangente = -pa.raideur_n_m * ecart - pa.amortissement_n_s_m * vt;
            let limite = pa.frottement * c.adherence * normale;
            if tangente.length() > limite {
                tangente = tangente.normalize_or_zero() * limite;
                self.ancres[i] = Some(pos + tangente / pa.raideur_n_m);
            }
            efforts.ajouter_monde(rot, bras, n * normale + tangente);
            contacts += 1;
        }

        let inertie = Vec3::from(f.inertie_kg_m2) * (self.masse / f.masse_kg);
        self.corps.integrer(self.masse, inertie, &efforts, h);

        // Turbine et gouverneur : tient le régime ; plafond de puissance ; mise en route progressive.
        let t = &f.turbine;
        let requise = principal.puissance + queue.puissance;
        self.regime_cible = if cmd.turbine {
            (self.regime_cible.max(self.omega_rotor.min(omega_nom)) + omega_nom / t.demarrage_s * h)
                .min(omega_nom)
        } else {
            0.0
        };
        let inertie_rotor = f.rotor.inertie_kg_m2;
        let turbine = if cmd.turbine {
            ((requise
                + inertie_rotor * omega_eff * t.gain_gouverneur * (self.regime_cible - self.omega_rotor))
                / t.rendement)
                .clamp(0.0, t.puissance_max_kw * 1000.0)
        } else {
            0.0
        };
        let frein = if self.omega_rotor > 0.0 {
            cmd.frein_rotor * COUPLE_FREIN
        } else {
            0.0
        };
        let domega = ((t.rendement * turbine - requise) / omega_eff - frein) / inertie_rotor * h;
        self.omega_rotor = (self.omega_rotor + domega).clamp(0.0, 1.15 * omega_nom);

        self.mesures = Mesures {
            pilotage: p,
            rotor: principal,
            queue,
            puissance_turbine_w: turbine,
            facteur_sol,
            hauteur_moyeu_m: hauteur,
            vitesse_air_m_s: v_air.length(),
            contacts,
        };
    }

    /// Aides : transforme les commandes du joueur en commandes effectives selon le niveau.
    #[allow(clippy::too_many_arguments)]
    fn piloter(
        &mut self,
        cmd: &CommandesVol,
        niveau: NiveauAide,
        h: f32,
        base: &EntreeRotor,
        base_queue: &EntreeRotor,
        bras_queue: f32,
        omega_eff: f32,
    ) -> Pilotage {
        if niveau == NiveauAide::Realiste {
            self.aides = EtatAides::default();
            return Pilotage {
                collectif: cmd.collectif,
                cyclique: cmd.cyclique,
                palonnier: cmd.palonnier,
            };
        }
        let f = Arc::clone(&self.fiche);
        let a = &f.aides;
        let w = self.corps.omega;
        let (w_tangage, w_roulis, w_lacet) = (w.x, -w.z, -w.y);

        // Lacet : vitesse de lacet demandée ; anticipation de la poussée de queue qui compense le couple du rotor.
        let q = &f.rotor_queue;
        let s = f.rotor.sens.signe();
        let couple = self.mesures.rotor.puissance / omega_eff;
        let pas_compense = pas_pour_poussee(base_queue, couple / bras_queue);
        let pal_anticipe =
            (q.pas_neutre_deg.to_radians() - pas_compense) / (s * q.pas_amplitude_deg.to_radians());
        let e_lacet = cmd.palonnier * a.lacet_max_deg_s.to_radians() - w_lacet;
        self.aides.integrale_lacet = (self.aides.integrale_lacet + e_lacet * h).clamp(-1.0, 1.0);
        let palonnier = (pal_anticipe + 1.5 * e_lacet + 0.8 * self.aides.integrale_lacet).clamp(-1.0, 1.0);

        if niveau == NiveauAide::Intermediaire {
            self.aides.ancre = None;
            self.aides.altitude_tenue = None;
            // Vitesses angulaires demandées (roulis droite, tangage nez en haut), PI : l'intégrale reprend les
            // moments constants (rotor de queue, centrage), sinon l'appareil roule lentement et se retourne.
            let e = Vec2::new(cmd.cyclique.x * 1.5 - w_roulis, -cmd.cyclique.y - w_tangage);
            self.aides.integrale_taux =
                (self.aides.integrale_taux + e * h).clamp(Vec2::splat(-1.0), Vec2::splat(1.0));
            let u = 0.8 * e + 1.2 * self.aides.integrale_taux;
            return Pilotage {
                collectif: cmd.collectif,
                cyclique: Vec2::new(u.x, -u.y).clamp(Vec2::splat(-1.0), Vec2::splat(1.0)),
                palonnier,
            };
        }

        // Assisté. Posé et sans demande de montée : collectif coupé, régulateurs remis à zéro.
        let monte = (cmd.collectif - 0.5) * 2.0;
        if self.mesures.contacts >= 2 && monte <= 0.05 {
            self.aides = EtatAides::default();
            return Pilotage {
                collectif: 0.0,
                cyclique: Vec2::ZERO,
                palonnier,
            };
        }
        let pos = self.corps.position;
        let v = self.corps.vitesse;
        let (avant, droite) = repere_cap(self.corps.rotation);
        let assiette_max = a.assiette_max_deg.to_radians();
        let (t_cible, r_cible) = if cmd.cyclique.length() > 0.05 {
            self.aides.ancre = None;
            self.aides.integrale_h = Vec2::ZERO;
            (-cmd.cyclique.y * assiette_max, cmd.cyclique.x * assiette_max)
        } else {
            // Manche relâché : position tenue (PID sur l'écart, sortie = accélération horizontale voulue).
            let ancre = *self.aides.ancre.get_or_insert(pos);
            let e = ancre - pos;
            let e = Vec2::new(e.dot(droite), e.dot(avant));
            let vh = Vec2::new(v.dot(droite), v.dot(avant));
            self.aides.integrale_h =
                (self.aides.integrale_h + e * h).clamp(Vec2::splat(-20.0), Vec2::splat(20.0));
            // Anticipation : la poussée du rotor de queue pousse la cellule de côté (droite si anti-horaire).
            let queue = s * self.mesures.queue.poussee / self.masse;
            let acc = 0.5 * e - 1.2 * vh + 0.1 * self.aides.integrale_h - Vec2::new(queue, 0.0);
            let max = 0.25;
            ((-acc.y / G).clamp(-max, max), (acc.x / G).clamp(-max, max))
        };
        let (tangage, roulis) = assiette(self.corps.rotation);
        let (kp, kd) = (2.5, 0.8);
        let cyclique = Vec2::new(
            kp * (r_cible - roulis) - kd * w_roulis,
            -(kp * (t_cible - tangage) - kd * w_tangage),
        )
        .clamp(Vec2::splat(-1.0), Vec2::splat(1.0));

        // Vertical : vitesse verticale demandée, ou altitude tenue ; anticipation du pas par le modèle du rotor.
        let vz_cible = if monte.abs() > 0.05 {
            self.aides.altitude_tenue = None;
            monte * a.vz_max_m_s
        } else {
            let alt = *self.aides.altitude_tenue.get_or_insert(pos.y);
            ((alt - pos.y) * 0.8).clamp(-a.vz_max_m_s, a.vz_max_m_s)
        };
        let e_vz = vz_cible - v.y;
        self.aides.integrale_vz = (self.aides.integrale_vz + e_vz * h).clamp(-5.0, 5.0);
        let az = 1.5 * e_vz + 0.3 * self.aides.integrale_vz;
        let haut = (self.corps.rotation * Vec3::Y).y.max(0.5);
        let poussee = self.masse * (G + az) / haut;
        let pas = pas_pour_poussee(base, poussee).to_degrees();
        let collectif =
            ((pas - f.rotor.pas_min_deg) / (f.rotor.pas_max_deg - f.rotor.pas_min_deg)).clamp(0.0, 1.0);
        Pilotage {
            collectif,
            cyclique,
            palonnier,
        }
    }
}

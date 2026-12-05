//! Physique d'un navire : corps rigide à 6 degrés de liberté, intégré à pas fixe (`FixedUpdate`), sans moteur
//! physique externe — le même calcul tourne sur le client et sur le serveur (autorité), avec la même houle
//! ([`mcf_meteo::Ocean`]) et le même vent ([`mcf_meteo::ChampVent`]).
//!
//! Forces : poids au centre de masse ; par tranche de carène, poussée d'Archimède (immersion partielle) et
//! résistance de l'eau (faible vers l'avant, forte de côté : la quille, et verticalement : amortissement du
//! tangage et du roulis) ; gouvernail (portance à l'arrière, proportionnelle au carré de la vitesse) ; voiles
//! (vent apparent, voir [`crate::voile`]). La gîte, le tangage et le roulis en découlent : rien n'est scripté.

use bevy::prelude::*;

use crate::carene::{Carene, immersion};
use crate::voile::{INCIDENCE_FASEYEMENT_DEG, Voile, force_voile, reglage_optimal};

/// Pesanteur (m/s²).
pub const G: f32 = 9.81;
/// Masse volumique de l'eau de mer (kg/m³).
pub const RHO_EAU: f32 = 1025.0;
/// Mètres par seconde → nœuds.
pub const NOEUDS_PAR_MS: f32 = 1.943_844;
/// Angle maximal de barre (degrés).
pub const BARRE_MAX_DEG: f32 = 35.0;

/// Résistance de l'eau par m³ immergé, dans le repère horizontal du cap (x avant, y vertical monde, z travers).
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct Resistance {
    /// Terme linéaire (N par m/s et par m³).
    pub lineaire: Vec3,
    /// Terme quadratique (N par (m/s)² et par m³).
    pub quadratique: Vec3,
    /// Amortissement angulaire propre (1/s), en plus de celui que donnent les tranches.
    pub angulaire: f32,
    /// Portance latérale de la quille et du plan de dérive (N par (m/s)² et par m³) : force de travers
    /// ∝ vitesse d'avance × vitesse de dérive, comme une aile à faible incidence. C'est elle qui empêche un voilier
    /// lancé de glisser sous le vent : quelques degrés de dérive suffisent à équilibrer la poussée latérale des voiles.
    pub quille: f32,
}

impl Default for Resistance {
    fn default() -> Self {
        Self {
            // Avant : coque fine (≈ 250 N à 1 m/s pour 20 m³ immergés) ; travers : quille ; vertical : tangage et
            // pilonnement amortis à environ deux tiers du critique pour un voilier de 20 t :
            // la coque traverse une crête sans emmagasiner un rebond de ressort.
            lineaire: Vec3::new(5.0, 6000.0, 300.0),
            quadratique: Vec3::new(12.5, 400.0, 300.0),
            angulaire: 0.15,
            // Quille de ~4 m² pour 20 m³ immergés : ½ ρ A 2π ≈ 13 kN par (m/s)², soit ~650 par m³ ; un peu plus
            // pour la coque elle-même (mesuré : dérive de 4 à 8° au travers au lieu de 15 à 28°).
            quille: 900.0,
        }
    }
}

/// Gouvernail.
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct Gouvernail {
    /// Position (repère du navire).
    pub position: Vec3,
    /// Surface (m²).
    pub surface_m2: f32,
}

/// Description physique d'un navire. Construite par [`Navire::nouveau`] (ou automatiquement depuis le modèle avec
/// [`crate::NavireAuto`]).
#[derive(Component, Debug, Clone)]
pub struct Navire {
    /// Masse (kg).
    pub masse_kg: f32,
    /// Centre de masse (repère du navire) : bas, c'est le lest qui redresse le navire.
    pub centre_masse: Vec3,
    /// Inertie (kg·m²) autour des axes du navire, au centre de masse.
    pub inertie: Vec3,
    /// Carène.
    pub carene: Carene,
    /// Gréement.
    pub voiles: Vec<Voile>,
    /// Gouvernail.
    pub gouvernail: Gouvernail,
    /// Résistance de l'eau.
    pub resistance: Resistance,
    /// Charges mobiles (point dans le repère du navire, masse en kg) : l'eau embarquée sur le pont
    /// ([`crate::eau_pont`]), plus tard la cargaison. Leur poids s'ajoute à celui du navire à leur point : un pont
    /// noyé d'un bord fait gîter et enfoncer le navire.
    pub charges: Vec<(Vec3, f32)>,
    /// Hauteurs d'eau lues sous la coque au dernier pas (sortie) : l'eau embarquée ([`crate::eau_pont`]) les
    /// réutilise au lieu de relire la mer, qui coûte cher.
    pub eau_lue: Option<EauSousCoque>,
    /// Eau lue à l'image précédente et durée de l'image (s), posée par le plugin avant les sous-pas : la vitesse
    /// verticale de la surface en est déduite, et l'amortissement vertical de la carène porte sur la vitesse de la
    /// coque **par rapport à l'eau**. Sans elle (`None`), l'eau est supposée immobile : dans les creux d'une
    /// tempête (surface qui monte à 2 m/s), la coque, freinée à ~1 m/s, se faisait recouvrir par la vague.
    pub eau_precedente: Option<(EauSousCoque, f32)>,
}

/// Hauteurs d'eau (monde) lues sur une grille `gx × gz` sous la coque, aux points `(x, 0, z)` du repère du navire.
#[derive(Debug, Clone, PartialEq)]
pub struct EauSousCoque {
    /// Points en longueur.
    pub gx: usize,
    /// Points en largeur.
    pub gz: usize,
    /// Coin (x, z) de la grille, repère du navire.
    pub min: Vec2,
    /// Étendue (x, z) de la grille.
    pub etendue: Vec2,
    /// Hauteurs, `i * gz + k`.
    pub hauteurs: Vec<f32>,
    /// Position et orientation du navire à la lecture (pour relire la même eau en un point du monde).
    pub repere: Transform,
}

impl EauSousCoque {
    /// Hauteur de l'eau (monde) sous le point `(x, z)` du repère du navire, interpolée (bilinéaire, bornée à la grille).
    pub fn hauteur(&self, lx: f32, lz: f32) -> f32 {
        let (gx, gz) = (self.gx.max(2), self.gz.max(2));
        let fx = ((lx - self.min.x) / self.etendue.x * (gx - 1) as f32).clamp(0.0, (gx - 1) as f32);
        let fz = ((lz - self.min.y) / self.etendue.y * (gz - 1) as f32).clamp(0.0, (gz - 1) as f32);
        let (i0, k0) = ((fx as usize).min(gx - 2), (fz as usize).min(gz - 2));
        let (tx, tz) = (fx - i0 as f32, fz - k0 as f32);
        let g = |i: usize, k: usize| self.hauteurs.get(i * gz + k).copied().unwrap_or(0.0);
        let a = g(i0, k0) + (g(i0 + 1, k0) - g(i0, k0)) * tx;
        let b = g(i0, k0 + 1) + (g(i0 + 1, k0 + 1) - g(i0, k0 + 1)) * tx;
        a + (b - a) * tz
    }

    /// Hauteur de l'eau sous le point du monde `p` (même grille, repère du navire au moment de la lecture).
    pub fn hauteur_monde(&self, p: Vec3) -> f32 {
        let l = self.repere.rotation.inverse() * (p - self.repere.translation);
        self.hauteur(l.x, l.z)
    }
}

/// Vitesse verticale maximale retenue pour la surface de l'eau (m/s) : au-delà, c'est un saut (météo changée d'un
/// coup, navire déplacé), pas une vague.
const VITESSE_EAU_MAX: f32 = 8.0;

impl Navire {
    /// Navire d'après sa carène et sa masse. `centre_masse` : `None` = centroïde de la carène, abaissé de 40 % de
    /// sa hauteur au-dessus de la quille (lest). Inertie : masse répartie comme le volume de la carène, +20 % pour
    /// la mâture. Gouvernail à l'arrière, 5 % de la surface du plan de dérive.
    pub fn nouveau(carene: Carene, masse_kg: f32, centre_masse: Option<Vec3>, voiles: Vec<Voile>) -> Self {
        let c = carene.centroide();
        let com = centre_masse.unwrap_or(Vec3::new(c.x, carene.min.y + (c.y - carene.min.y) * 0.6, 0.0));
        let volume = carene.volume().max(1e-6);
        let mut i = Vec3::ZERO;
        for t in carene.tranches() {
            let m = masse_kg * t.volume / volume;
            let r = t.centre - com;
            i += m * Vec3::new(
                r.y * r.y + r.z * r.z,
                r.x * r.x + r.z * r.z,
                r.x * r.x + r.y * r.y,
            );
        }
        let i = (i * 1.2).max(Vec3::splat(1.0));
        let longueur = carene.max.x - carene.min.x;
        let tirant = carene.flottaison_au_repos(masse_kg, RHO_EAU) - carene.min.y;
        let gouvernail = Gouvernail {
            position: Vec3::new(carene.min.x, carene.min.y + tirant * 0.5, 0.0),
            surface_m2: (0.05 * longueur * tirant).max(0.2),
        };
        Self {
            masse_kg,
            centre_masse: com,
            inertie: i,
            carene,
            voiles,
            gouvernail,
            resistance: Resistance::default(),
            charges: Vec::new(),
            eau_lue: None,
            eau_precedente: None,
        }
    }
}

/// Vitesses du navire.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Reflect)]
pub struct Mouvement {
    /// Vitesse du centre de masse (m/s, monde).
    pub vitesse: Vec3,
    /// Vitesse angulaire (rad/s, monde).
    pub vitesse_angulaire: Vec3,
}

/// Ordres de l'équipage (le jeu les écrit : joueur, IA, réseau).
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
pub struct Barre {
    /// Barre, −1 (bâbord) à 1 (tribord).
    pub barre: f32,
    /// Voilure établie, 0 (voiles serrées) à 1 (toute la toile).
    pub voilure: f32,
    /// L'équipage règle les voiles tout seul (sinon le jeu écrit `Voile::reglage_deg`).
    pub reglage_auto: bool,
}

impl Default for Barre {
    fn default() -> Self {
        Self {
            barre: 0.0,
            voilure: 1.0,
            reglage_auto: true,
        }
    }
}

/// Allure (angle entre le cap et la direction d'où vient le vent réel).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Reflect)]
pub enum Allure {
    /// Moins de 35° : zone morte, on n'avance pas à la voile.
    #[default]
    BoutAuVent,
    /// 35° à 60°.
    Pres,
    /// 60° à 110°.
    Travers,
    /// 110° à 160°.
    Largue,
    /// Plus de 160°.
    VentArriere,
}

impl Allure {
    /// Allure pour un angle au vent réel (degrés, 0 = vent de face).
    pub fn depuis_angle(deg: f32) -> Self {
        match deg.abs() {
            a if a < 35.0 => Self::BoutAuVent,
            a if a < 60.0 => Self::Pres,
            a if a < 110.0 => Self::Travers,
            a if a < 160.0 => Self::Largue,
            _ => Self::VentArriere,
        }
    }

    /// Nom affiché.
    pub const fn nom(self) -> &'static str {
        match self {
            Self::BoutAuVent => "bout au vent",
            Self::Pres => "pres",
            Self::Travers => "vent de travers",
            Self::Largue => "largue",
            Self::VentArriere => "vent arriere",
        }
    }
}

/// État lisible du navire (interface, son, réseau), recalculé à chaque pas.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Reflect)]
pub struct EtatNavigation {
    /// Vitesse sur l'avant (nœuds).
    pub vitesse_noeuds: f32,
    /// Vitesse horizontale totale (m/s).
    pub vitesse_sol: f32,
    /// Gîte (degrés, positive sur tribord).
    pub gite_deg: f32,
    /// Vent réel (m/s, monde).
    pub vent_reel: Vec3,
    /// Vent apparent (m/s, monde).
    pub vent_apparent: Vec3,
    /// Angle du vent réel au cap (degrés, 0 = de face).
    pub angle_vent_deg: f32,
    /// Allure.
    pub allure: Allure,
    /// Part de la carène sous l'eau (0 à 1).
    pub immersion: f32,
}

/// Réglages globaux de la navigation.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Reflect)]
pub struct ReglagesNavigation {
    /// Facteur « spectacle » sur les vitesses : 1 = physique, 1,6 = 60 % plus rapide (la résistance à l'avance est
    /// divisée par son carré). Logique gardée : les allures, la gîte et les manœuvres ne changent pas.
    pub spectacle: f32,
    /// Sous-pas par pas fixe.
    pub sous_pas: u32,
    /// Points où la hauteur d'eau est lue sous la coque (longueur × largeur), interpolés pour chaque tranche :
    /// l'eau exacte (houle + mer du vent + vagues de bord) coûte ~33 µs par point.
    pub grille_eau: [u32; 2],
    /// Le poids de l'eau embarquée sur le pont pèse sur le navire ([`Navire::charges`]). Coupé par défaut : sans
    /// réglage des sabords de décharge et de l'inertie de l'eau, un pont noyé fait chavirer le navire et la
    /// simulation diverge (mesuré sur la démo par tempête).
    pub eau_embarquee_pese: bool,
}

impl Default for ReglagesNavigation {
    fn default() -> Self {
        Self {
            spectacle: 1.6,
            sous_pas: 2,
            grille_eau: [5, 3],
            eau_embarquee_pese: false,
        }
    }
}

/// Vent apparent (m/s) au-delà duquel l'équipage prend des ris (navigation simple) : la poussée reste celle de ce vent.
pub const VENT_RIS_MS: f32 = 13.0;
/// Gîte (degrés) à partir de laquelle l'équipage choque les écoutes (navigation simple).
pub const GITE_CHOQUE_DEG: f32 = 12.0;
/// Gîte (degrés) à partir de laquelle même en navigation experte l'équipage choque pour ne pas chavirer.
pub const GITE_SECURITE_DEG: f32 = 30.0;

/// Part de la toile qui porte vraiment, selon l'équipage : ris quand le vent apparent dépasse [`VENT_RIS_MS`]
/// (surface en (V_ris / V)², la force reste constante), puis écoutes choquées progressivement au-delà de
/// [`GITE_CHOQUE_DEG`] (12° de plus : il ne reste qu'un quart de la toile qui porte). En navigation experte
/// (`auto` faux), le joueur règle : seule la sécurité au-delà de [`GITE_SECURITE_DEG`] s'applique.
pub fn toile_equipage(vent_apparent: f32, gite_deg: f32, auto: bool) -> f32 {
    let choque = |seuil: f32| 1.0 - 0.75 * ((gite_deg.abs() - seuil) / 12.0).clamp(0.0, 1.0);
    if !auto {
        return choque(GITE_SECURITE_DEG);
    }
    let ris = if vent_apparent > VENT_RIS_MS {
        {
            let r = VENT_RIS_MS / vent_apparent;
            (r * r).max(0.15)
        }
    } else {
        1.0
    };
    ris * choque(GITE_CHOQUE_DEG)
}

/// Un pas de simulation. `eau(x, z)` : hauteur de l'eau ; `vent(p)` : vent réel au point `p` (monde). Fonction
/// pure : testable et rejouable (serveur).
#[allow(clippy::too_many_arguments)]
pub fn pas_simulation(
    navire: &mut Navire,
    t: &mut Transform,
    m: &mut Mouvement,
    barre: &Barre,
    eau: &dyn Fn(f32, f32) -> f32,
    vent: &dyn Fn(Vec3) -> Vec3,
    reglages: &ReglagesNavigation,
    dt: f32,
) -> EtatNavigation {
    let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
    let rot = t.rotation;
    let inv = rot.inverse();
    // Le pilonnement doit freiner verticalement, même lorsque la coque tangue ou gîte.
    // Dans le repère incliné, ce frein très fort devenait une poussée horizontale parasite.
    let direction = (rot * Vec3::X).xz().normalize_or(Vec2::X);
    let avant_eau = Vec3::new(direction.x, 0.0, direction.y);
    let travers_eau = Vec3::new(-direction.y, 0.0, direction.x);
    let repere_eau = |v: Vec3| Vec3::new(v.dot(avant_eau), v.y, v.dot(travers_eau));
    let force_eau = |v: Vec3| avant_eau * v.x + Vec3::Y * v.y + travers_eau * v.z;
    let com = t.translation + rot * navire.centre_masse;
    let mut force = Vec3::NEG_Y * navire.masse_kg * G;
    let mut couple = Vec3::ZERO;
    for (p, kg) in &navire.charges {
        if !(p.is_finite() && kg.is_finite() && *kg > 0.0) {
            continue;
        }
        let poids = Vec3::NEG_Y * *kg * G;
        force += poids;
        couple += (t.translation + rot * *p - com).cross(poids);
    }
    let vitesse_point = |p: Vec3| m.vitesse + m.vitesse_angulaire.cross(p - com);
    let s = reglages.spectacle.max(0.1);
    let mut res = navire.resistance;
    res.lineaire.x /= s * s;
    res.quadratique.x /= s * s;

    // 1. Carène : Archimède et résistance de l'eau, tranche par tranche. L'eau est lue sur une petite grille sous
    // la coque puis interpolée (bilinéaire dans le repère du navire).
    let (gx, gz) = (
        reglages.grille_eau[0].clamp(2, 32) as usize,
        reglages.grille_eau[1].clamp(2, 32) as usize,
    );
    let (cmin, cmax) = (navire.carene.min, navire.carene.max);
    let etendue = (cmax - cmin).max(Vec3::splat(1e-3));
    let mut grille = vec![0.0f32; gx * gz];
    for i in 0..gx {
        for k in 0..gz {
            let lx = cmin.x + etendue.x * i as f32 / (gx - 1) as f32;
            let lz = cmin.z + etendue.z * k as f32 / (gz - 1) as f32;
            let w = t.translation + rot * Vec3::new(lx, 0.0, lz);
            grille[i * gz + k] = eau(w.x, w.z);
        }
    }
    let lue = EauSousCoque {
        gx,
        gz,
        min: Vec2::new(cmin.x, cmin.z),
        etendue: Vec2::new(etendue.x, etendue.z),
        hauteurs: grille,
        repere: *t,
    };
    let eau_locale = |lx: f32, lz: f32| lue.hauteur(lx, lz);
    // Vitesse verticale de la surface sous un point du monde : même point, eau de l'image précédente.
    let vitesse_eau = |p: Vec3, h: f32| match &navire.eau_precedente {
        Some((avant, duree)) if *duree > 1e-4 && *duree <= 0.25 => {
            ((h - avant.hauteur_monde(p)) / duree).clamp(-VITESSE_EAU_MAX, VITESSE_EAU_MAX)
        }
        _ => 0.0,
    };
    let (mut immerge, total) = (0.0, navire.carene.volume().max(1e-6));
    let derive_navire = repere_eau(m.vitesse);
    for col in &navire.carene.colonnes {
        let Some(milieu) = col.tranches.get(col.tranches.len() / 2) else {
            continue;
        };
        let h = eau_locale(milieu.centre.x, milieu.centre.z);
        let w_eau = vitesse_eau(t.translation + rot * milieu.centre, h);
        for tr in &col.tranches {
            let c = t.translation + rot * tr.centre;
            let v = tr.volume * immersion(h - c.y, tr.hauteur);
            if v <= 0.0 {
                continue;
            }
            immerge += v;
            let vl = repere_eau(vitesse_point(c)) - Vec3::Y * w_eau;
            let mut fl = -v * (res.lineaire * vl + res.quadratique * vl * vl.abs());
            // Quille : sur la dérive du navire (vitesse du centre de masse), pas sur celle de la tranche, sinon elle
            // freinerait aussi la giration (l'avant et l'arrière glissent en sens contraires quand on tourne).
            fl.z -= v * res.quille * derive_navire.x.abs() * derive_navire.z;
            let f = Vec3::Y * RHO_EAU * G * v + force_eau(fl);
            force += f;
            couple += (c - com).cross(f);
        }
    }
    let part = (immerge / total).clamp(0.0, 1.0);

    // 2. Gouvernail : portance latérale ∝ vitesse² de l'eau sur la pelle (barre tribord : l'arrière part sur bâbord).
    {
        let g = navire.gouvernail;
        let p = t.translation + rot * g.position;
        let u = vitesse_point(p).dot(avant_eau);
        let angle = (barre.barre.clamp(-1.0, 1.0) * BARRE_MAX_DEG).to_radians();
        let q = 0.5 * RHO_EAU * g.surface_m2 * s * u * u.abs();
        let fl = Vec3::new(
            -q.abs() * 0.1 * bevy::math::ops::sin(angle).abs(),
            0.0,
            -q * 1.2 * bevy::math::ops::sin(2.0 * angle),
        );
        let f = force_eau(fl) * part.clamp(0.0, 1.0).sqrt();
        force += f;
        couple += (p - com).cross(f);
    }

    // 3. Voiles. En navigation simple, l'équipage prend des ris dans le vent fort et choque quand le navire se couche
    // (voir `toile_equipage`) ; en navigation experte, il ne choque qu'au-delà de la gîte de sécurité.
    let haut = rot * Vec3::Y;
    let gite_actuelle = bevy::math::ops::asin((-(rot * Vec3::Z).y).clamp(-1.0, 1.0)).to_degrees();
    let mut vent_reel = Vec3::ZERO;
    let mut vent_apparent = Vec3::ZERO;
    for voile in &mut navire.voiles {
        let p = t.translation + rot * voile.centre;
        let w = vent(p);
        vent_reel = w;
        let apparent = w - vitesse_point(p);
        vent_apparent = apparent;
        let mut al = inv * apparent;
        al.y = 0.0;
        if barre.reglage_auto {
            // L'équipage borde à son rythme (30° par seconde), pas instantanément.
            let vise = reglage_optimal(voile, al);
            let ecart = vise - voile.reglage_deg;
            voile.reglage_deg += ecart.clamp(-30.0 * dt, 30.0 * dt);
        }
        let equipage = toile_equipage(al.length(), gite_actuelle, barre.reglage_auto);
        let surface = voile.surface_m2 * barre.voilure.clamp(0.0, 1.0) * equipage * haut.y.max(0.0);
        let (fl, alpha, cote) = force_voile(al, voile.normale(voile.reglage_deg), surface);
        let f = rot * fl;
        force += f;
        couple += (p - com).cross(f);
        let force_vent = (al.length() / 12.0).clamp(0.0, 1.0);
        let fasey = if al.length() > 1.5 {
            1.0 - (alpha.to_degrees() / INCIDENCE_FASEYEMENT_DEG).clamp(0.0, 1.0)
        } else {
            0.0
        };
        voile.faseyement = fasey;
        voile.gonflement = (force_vent * (1.0 - fasey) * barre.voilure.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        voile.cote = cote;
        voile.force = f;
    }

    // 4. Amortissement angulaire propre, puis intégration (Euler semi-implicite ; masse ajoutée de l'eau : +15 %).
    let i_monde_inv = |v: Vec3| rot * ((inv * v) / navire.inertie);
    couple -= m.vitesse_angulaire * res.angulaire * (navire.inertie.length() / 3f32.sqrt());
    m.vitesse += force / (navire.masse_kg * 1.15) * dt;
    m.vitesse_angulaire += i_monde_inv(couple) * dt;
    if !m.vitesse.is_finite() || !m.vitesse_angulaire.is_finite() {
        *m = Mouvement::default();
    }
    // Le point suivi est le centre de masse : l'origine du modèle tourne autour de lui.
    let com_suivant = com + m.vitesse * dt;
    let w = m.vitesse_angulaire * dt;
    let rot_suivante = if w.length_squared() > 1e-12 {
        (Quat::from_scaled_axis(w) * rot).normalize()
    } else {
        rot
    };
    t.rotation = rot_suivante;
    t.translation = com_suivant - rot_suivante * navire.centre_masse;

    // 5. État lisible.
    let avant = rot_suivante * Vec3::X;
    let avant_h = Vec3::new(avant.x, 0.0, avant.z).normalize_or(Vec3::X);
    let vient_de = -Vec3::new(vent_reel.x, 0.0, vent_reel.z).normalize_or(Vec3::X);
    let angle_vent = bevy::math::ops::acos(avant_h.dot(vient_de).clamp(-1.0, 1.0)).to_degrees();
    let tribord = rot_suivante * Vec3::Z;
    navire.eau_lue = Some(lue);
    EtatNavigation {
        vitesse_noeuds: m.vitesse.dot(avant_h) * NOEUDS_PAR_MS,
        vitesse_sol: Vec3::new(m.vitesse.x, 0.0, m.vitesse.z).length(),
        gite_deg: bevy::math::ops::asin((-tribord.y).clamp(-1.0, 1.0)).to_degrees(),
        vent_reel,
        vent_apparent,
        angle_vent_deg: angle_vent,
        allure: Allure::depuis_angle(angle_vent),
        immersion: part,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voile::TypeVoile;

    fn voilier() -> Navire {
        let carene = Carene::boite(14.0, 4.4, 3.0, 0.5);
        let voile = Voile {
            nom: "grand".into(),
            type_voile: TypeVoile::Carree,
            centre: Vec3::new(1.5, 8.0, 0.0),
            pivot: Vec3::new(1.0, 8.0, 0.0),
            surface_m2: 90.0,
            reglage_deg: 0.0,
            gonflement: 0.0,
            faseyement: 0.0,
            cote: 1.0,
            force: Vec3::ZERO,
        };
        Navire::nouveau(carene, 40_000.0, Some(Vec3::new(0.0, 0.6, 0.0)), vec![voile])
    }

    /// Un voilier lancé rencontre une crête isolée, sans propulsion pendant l'impact.
    /// La résistance peut lui retirer de l'énergie, pas le relancer en arrière.
    #[test]
    fn traverse_une_crete_sans_effet_de_recul() {
        fn passage(amplitude: f32, cap: f32) -> (f32, f32, f32) {
            let mut n = voilier();
            let y = -n.carene.flottaison_au_repos(n.masse_kg, RHO_EAU);
            let rotation = Quat::from_rotation_y(cap);
            let avant = rotation * Vec3::X;
            let mut t = Transform::from_xyz(0.0, y, 0.0).with_rotation(rotation);
            let mut m = Mouvement {
                vitesse: avant * 4.0,
                ..default()
            };
            let r = ReglagesNavigation::default();
            let b = Barre {
                voilure: 0.0,
                ..default()
            };
            let dt = 1.0 / 120.0;
            let (mut minimum, mut vertical) = (4.0_f32, 0.0_f32);
            for i in 0..1440 {
                let secondes = i as f32 * dt;
                pas_simulation(
                    &mut n,
                    &mut t,
                    &mut m,
                    &b,
                    &|x, z| {
                        let u = (x * avant.x + z * avant.z + 4.0 * secondes - 18.0) / 5.0;
                        amplitude * ops::exp(-u * u)
                    },
                    &|_| Vec3::ZERO,
                    &r,
                    dt,
                );
                minimum = minimum.min(m.vitesse.dot(avant));
                vertical = vertical.max(m.vitesse.y.abs());
            }
            (minimum, m.vitesse.dot(avant), vertical)
        }
        let calme = passage(0.0, 0.0);
        let vague = passage(3.0, 0.0);
        eprintln!(
            "Crête 3 m : vitesse min {:.3}, finale {:.3}, verticale max {:.3} m/s ; calme finale {:.3}",
            vague.0, vague.1, vague.2, calme.1
        );
        assert!(vague.0 > 0.0, "recul après la vague : {vague:?}");
        assert!(
            vague.1 > calme.1 * 0.6,
            "élan perdu dans une seule crête : {vague:?} vs {calme:?}"
        );
        assert!(
            vague.1 < 4.05,
            "la crête de face crée une propulsion parasite : {vague:?}"
        );
        assert!(vague.2 < 2.2, "la coque ressort en bondissant : {vague:?}");
        let autre_cap = passage(3.0, 0.9);
        assert!(
            (autre_cap.1 - vague.1).abs() < 0.002 && (autre_cap.2 - vague.2).abs() < 0.002,
            "la réaction dépend des axes du monde : {vague:?} vs {autre_cap:?}"
        );
    }

    fn simuler(
        n: &mut Navire,
        t: &mut Transform,
        m: &mut Mouvement,
        b: &Barre,
        vent: Vec3,
        secondes: f32,
    ) -> EtatNavigation {
        let r = ReglagesNavigation::default();
        let mut e = EtatNavigation::default();
        let dt = 1.0 / 120.0;
        for _ in 0..(secondes / dt) as u32 {
            e = pas_simulation(n, t, m, b, &|_, _| 0.0, &|_| vent, &r, dt);
        }
        e
    }

    #[test]
    fn flotte_a_son_tirant_d_eau_en_eau_calme() {
        let mut n = voilier();
        let attendu = -n.carene.flottaison_au_repos(n.masse_kg, RHO_EAU);
        let mut t = Transform::from_xyz(0.0, 1.0, 0.0);
        let mut m = Mouvement::default();
        let sans_toile = Barre {
            voilure: 0.0,
            ..default()
        };
        simuler(&mut n, &mut t, &mut m, &sans_toile, Vec3::ZERO, 30.0);
        assert!(
            (t.translation.y - attendu).abs() < 0.05,
            "{} vs {attendu}",
            t.translation.y
        );
        assert!(m.vitesse.length() < 0.05, "au repos : {}", m.vitesse);
    }

    #[test]
    fn se_redresse_apres_une_gite() {
        let mut n = voilier();
        let y = -n.carene.flottaison_au_repos(n.masse_kg, RHO_EAU);
        let mut t = Transform::from_xyz(0.0, y, 0.0).with_rotation(Quat::from_rotation_x(0.35));
        let mut m = Mouvement::default();
        let b = Barre {
            voilure: 0.0,
            ..default()
        };
        let e = simuler(&mut n, &mut t, &mut m, &b, Vec3::ZERO, 40.0);
        assert!(e.gite_deg.abs() < 2.0, "gîte restante {}", e.gite_deg);
    }

    #[test]
    fn avance_vent_arriere_et_gite_vent_de_travers() {
        let mut n = voilier();
        let y = -n.carene.flottaison_au_repos(n.masse_kg, RHO_EAU);
        let mut t = Transform::from_xyz(0.0, y, 0.0);
        let mut m = Mouvement::default();
        // Vent arrière de 10 m/s (souffle vers +X).
        let e = simuler(&mut n, &mut t, &mut m, &Barre::default(), Vec3::X * 10.0, 60.0);
        assert!(e.vitesse_noeuds > 3.0, "vitesse {} nd", e.vitesse_noeuds);
        assert_eq!(e.allure, Allure::VentArriere);
        // Vent de travers (souffle vers +Z, vient de bâbord) : on avance et on gîte sous le vent (tribord).
        let mut t = Transform::from_xyz(0.0, y, 0.0);
        let mut m = Mouvement::default();
        let e = simuler(&mut n, &mut t, &mut m, &Barre::default(), Vec3::Z * 10.0, 60.0);
        assert!(e.vitesse_noeuds > 1.0, "vitesse {} nd", e.vitesse_noeuds);
        assert!(e.gite_deg > 0.3, "gîte sous le vent attendue : {}", e.gite_deg);
        assert!(e.gite_deg < 30.0, "chavire presque : {}", e.gite_deg);
    }

    /// Navire proche de ceux des modèles (`NavireAuto`) : masse au déplacement à 35 % du creux, centre de masse
    /// par défaut, beaucoup de toile haut perchée (gréement carré + foc).
    fn trois_mats() -> Navire {
        let carene = Carene::boite(24.0, 6.0, 4.0, 0.5);
        let masse = RHO_EAU * carene.volume_sous(carene.min.y + 0.35 * (carene.max.y - carene.min.y));
        let carree = |x: f32, y: f32, s: f32| Voile {
            nom: format!("v{x}"),
            type_voile: TypeVoile::Carree,
            centre: Vec3::new(x, y, 0.0),
            pivot: Vec3::new(x, y, 0.0),
            surface_m2: s,
            reglage_deg: 0.0,
            gonflement: 0.0,
            faseyement: 0.0,
            cote: 1.0,
            force: Vec3::ZERO,
        };
        let foc = Voile {
            type_voile: TypeVoile::Longitudinale,
            ..carree(11.0, 9.0, 60.0)
        };
        Navire::nouveau(
            carene,
            masse,
            None,
            vec![
                carree(6.0, 13.0, 180.0),
                carree(-2.0, 14.0, 200.0),
                carree(-9.0, 11.0, 120.0),
                foc,
            ],
        )
    }

    /// (gîte moyenne °, gîte max °, dérive °, vitesse nd) sur les 30 dernières secondes de 90 s de vent réel
    /// `vent` (m/s, souffle vers +Z : vient de bâbord, vent de travers), cap tenu vers +X.
    fn travers(n: &mut Navire, vent: f32) -> (f32, f32, f32, f32) {
        let y = -n.carene.flottaison_au_repos(n.masse_kg, RHO_EAU);
        let mut t = Transform::from_xyz(0.0, y, 0.0);
        let mut m = Mouvement::default();
        let r = ReglagesNavigation::default();
        let dt = 1.0 / 120.0;
        let (mut somme, mut max, mut derive, mut vitesse, mut k) = (0.0, 0.0f32, 0.0, 0.0, 0.0);
        for i in 0..(90.0 / dt) as u32 {
            // Barreur : garde le cap +X (barre proportionnelle à l'écart de cap).
            let avant = t.rotation * Vec3::X;
            let cap = bevy::math::ops::atan2(avant.z, avant.x);
            let b = Barre {
                barre: (cap * 3.0 - m.vitesse_angulaire.y).clamp(-1.0, 1.0),
                ..Barre::default()
            };
            let e = pas_simulation(n, &mut t, &mut m, &b, &|_, _| 0.0, &|_| Vec3::Z * vent, &r, dt);
            if i as f32 * dt > 60.0 {
                let l = t.rotation.inverse() * m.vitesse;
                somme += e.gite_deg;
                max = max.max(e.gite_deg.abs());
                derive += bevy::math::ops::atan2(l.z, l.x.abs().max(0.1)).to_degrees();
                vitesse += e.vitesse_noeuds;
                k += 1.0;
            }
        }
        (somme / k, max, derive / k, vitesse / k)
    }

    /// Ressenti au vent de travers (demande d'Aroun, 2026-12-03 : les navires se couchaient, dérivaient et
    /// n'avançaient plus dès qu'il y avait du vent). Brise (8 m/s), vent frais (12 m/s), coup de vent (16 m/s).
    #[test]
    fn vent_de_travers_sans_se_coucher() {
        for (nom, mut n) in [("voilier", voilier()), ("trois-mâts", trois_mats())] {
            for vent in [8.0, 12.0, 16.0] {
                let (gite, max, derive, nd) = travers(&mut n, vent);
                eprintln!(
                    "{nom} vent {vent} m/s : gîte {gite:.1}° (max {max:.1}°), dérive {derive:.1}°, {nd:.1} nd"
                );
                assert!(max < 20.0, "{nom} se couche par {vent} m/s : {max:.1}°");
                assert!(derive.abs() < 8.0, "{nom} dérive par {vent} m/s : {derive:.1}°");
                assert!(nd > 3.0, "{nom} n'avance pas par {vent} m/s : {nd:.1} nd");
            }
        }
    }

    /// Ris et choque de l'équipage : rien par brise, force constante au-delà du vent de ris, toile réduite quand
    /// le navire se couche ; en experte, seulement la sécurité.
    #[test]
    fn l_equipage_reduit_la_toile() {
        assert_eq!(toile_equipage(8.0, 5.0, true), 1.0);
        let f = |v: f32| v * v * toile_equipage(v, 0.0, true);
        assert!(
            (f(26.0) - f(VENT_RIS_MS)).abs() < 1.0,
            "{} vs {}",
            f(26.0),
            f(VENT_RIS_MS)
        );
        assert!((toile_equipage(8.0, 30.0, true) - 0.25).abs() < 1e-6);
        assert_eq!(toile_equipage(25.0, 20.0, false), 1.0);
        assert!(toile_equipage(25.0, 40.0, false) < 0.6);
    }

    #[test]
    fn la_barre_fait_tourner_quand_on_avance() {
        let mut n = voilier();
        let y = -n.carene.flottaison_au_repos(n.masse_kg, RHO_EAU);
        let mut t = Transform::from_xyz(0.0, y, 0.0);
        let mut m = Mouvement {
            vitesse: Vec3::X * 4.0,
            ..default()
        };
        let b = Barre {
            barre: 1.0,
            voilure: 0.0,
            ..default()
        };
        simuler(&mut n, &mut t, &mut m, &b, Vec3::ZERO, 6.0);
        // Barre à tribord : l'avant part vers +Z (tribord).
        let avant = t.rotation * Vec3::X;
        assert!(avant.z > 0.1, "cap {avant}");
    }

    #[test]
    fn zone_morte_on_n_avance_pas_face_au_vent() {
        let mut n = voilier();
        let y = -n.carene.flottaison_au_repos(n.masse_kg, RHO_EAU);
        let mut t = Transform::from_xyz(0.0, y, 0.0);
        let mut m = Mouvement::default();
        // Vent de face (souffle vers −X).
        let e = simuler(
            &mut n,
            &mut t,
            &mut m,
            &Barre::default(),
            Vec3::NEG_X * 10.0,
            30.0,
        );
        assert!(e.vitesse_noeuds < 0.5, "{} nd face au vent", e.vitesse_noeuds);
        assert_eq!(e.allure, Allure::BoutAuVent);
    }
}

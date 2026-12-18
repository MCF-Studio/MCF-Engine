//! Génération d'une cellule : tirages, filtres (zone, bosquets, lisière, exclusions), puis espacement.
//!
//! Espacement (disque de Poisson sans ordre de calcul) : chaque tirage valide a une priorité (hachage). Un tirage
//! est gardé si aucun tirage valide de priorité plus haute n'est trop près de lui, dans sa cellule ou dans les
//! cellules voisines. La règle ne dépend que des tirages, jamais de l'ordre des cellules : une cellule se calcule
//! seule, en parallèle, et donne le même résultat sur l'éditeur, le client et le serveur.

use crate::bruit::bosquets;
use crate::densite::CoucheDensite;
use crate::geometrie::Boite;
use crate::hachage::{Alea, combiner};
use crate::neige::NeigeAltitude;
use crate::obstacles::{Obstacles, ObstaclesLocaux, Terrain};
use crate::pinceau::{PinceauDensite, Pinceaux};
use crate::prereglage::{Espece, Prereglage, Sorte};
use crate::zone::{Cellule, Zone};
use crate::{CM_PAR_CELLULE, ErreurVegetation, MAX_INSTANCES_CELLULE, Motif, SURFACE_CELLULE_HA};

/// Identifiant stable d'une instance : zone, cellule, rang du tirage dans la cellule. Il ne change pas quand une
/// autre instance disparaît (arbre abattu, route posée plus loin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IdInstance {
    /// Zone.
    pub zone: u32,
    /// Cellule.
    pub cellule: Cellule,
    /// Rang du tirage dans la cellule.
    pub rang: u16,
}

/// Une plante placée. Position quantifiée au centimètre (entiers : aucun écart de calcul entre machines).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instance {
    /// Identifiant stable.
    pub id: IdInstance,
    /// Rang de l'espèce dans le préréglage.
    pub espece: u16,
    /// Identifiant de l'espèce dans le catalogue.
    pub catalogue: u32,
    /// Position X, en centimètres.
    pub x_cm: i32,
    /// Position Z, en centimètres.
    pub z_cm: i32,
    /// Altitude du sol au pied, en mètres (donnée par le [`Terrain`]).
    pub altitude_m: f32,
    /// Échelle, en millièmes (1 000 = taille nominale).
    pub echelle_milliemes: u16,
    /// Rotation autour de Y (65 536 = un tour).
    pub rotation: u16,
    /// Inclinaison, en milliradians.
    pub inclinaison_mrad: u16,
    /// Direction de l'inclinaison autour de Y (65 536 = un tour).
    pub inclinaison_direction: u16,
}

impl Instance {
    /// Position (X, Y, Z), en mètres.
    pub fn position_m(&self) -> [f32; 3] {
        [
            self.x_cm as f32 / 100.0,
            self.altitude_m,
            self.z_cm as f32 / 100.0,
        ]
    }

    /// Échelle (1,0 = taille nominale).
    pub fn echelle(&self) -> f32 {
        f32::from(self.echelle_milliemes) / 1000.0
    }

    /// Rotation autour de Y, en radians.
    pub fn rotation_rad(&self) -> f32 {
        f32::from(self.rotation) * (std::f32::consts::TAU / 65_536.0)
    }
}

/// Compteurs d'une génération (compteurs d'instances de l'éditeur, diagnostic des exclusions).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bilan {
    /// Tirages faits dans les cellules calculées.
    pub tirages: u32,
    /// Tirages refusés, par motif (indice = `Motif as usize`).
    pub refus: [u32; Motif::NOMBRE],
    /// Tirages valides retirés par l'espacement.
    pub espacement: u32,
    /// Instances gardées.
    pub gardees: u32,
}

impl Bilan {
    /// Tirages refusés pour ce motif.
    pub fn refus(&self, m: Motif) -> u32 {
        self.refus[m as usize]
    }

    /// Ajoute les compteurs d'un autre bilan.
    pub fn ajouter(&mut self, autre: &Bilan) {
        self.tirages += autre.tirages;
        for (a, b) in self.refus.iter_mut().zip(autre.refus) {
            *a += b;
        }
        self.espacement += autre.espacement;
        self.gardees += autre.gardees;
    }
}

/// Pas le plus fin de [`Generateur::generer_grille`] (m) : 128 cases par côté de cellule, rang < 2^16.
pub const PAS_GRILLE_MIN_M: f32 = 0.5;
/// Pas le plus large de [`Generateur::generer_grille`] (m).
pub const PAS_GRILLE_MAX_M: f32 = 8.0;
/// Sel des graines de la grille (herbe dense) : tirages indépendants de ceux de [`Generateur::generer_cellule`].
const SEL_GRILLE: u64 = 0x6E55_E0DE_45E0_0005;

/// Valeurs d'un tirage, avant les filtres (ordre des tirages : voir [`Generateur::evaluer`]).
struct Tirage {
    x_cm: i32,
    z_cm: i32,
    u_densite: f32,
    u_espece: f32,
    u_echelle: f32,
    angles: u64,
    u_inclinaison: f32,
}

struct Candidat {
    instance: Instance,
    priorite: u64,
    espacement_cm: i64,
}

impl Candidat {
    fn cle(&self) -> (u64, IdInstance) {
        (self.priorite, self.instance.id)
    }

    fn trop_pres(&self, o: &Candidat) -> bool {
        let dx = i64::from(self.instance.x_cm - o.instance.x_cm);
        let dz = i64::from(self.instance.z_cm - o.instance.z_cm);
        let s = self.espacement_cm + o.espacement_cm;
        // distance < (sa + sb) / 2, sans division.
        4 * (dx * dx + dz * dz) < s * s
    }
}

/// Où pousse la végétation : une zone polygonale (V1, V2) ou une image de densité peinte (biome, N1).
enum Emprise<'a> {
    Zone(&'a Zone),
    Peinte {
        id: u32,
        graine: u64,
        densite: f32,
        couche: &'a CoucheDensite,
        boite: Boite,
    },
}

impl Emprise<'_> {
    fn id(&self) -> u32 {
        match self {
            Emprise::Zone(z) => z.id,
            Emprise::Peinte { id, .. } => *id,
        }
    }
    fn graine(&self) -> u64 {
        match self {
            Emprise::Zone(z) => z.graine,
            Emprise::Peinte { graine, .. } => *graine,
        }
    }
    fn boite(&self) -> Boite {
        match self {
            Emprise::Zone(z) => z.polygone.boite(),
            Emprise::Peinte { boite, .. } => *boite,
        }
    }
    /// La cellule peut-elle porter des tirages ?
    fn touche(&self, c: Cellule) -> bool {
        match self {
            Emprise::Zone(z) => z.polygone.boite().recoupe(&c.boite()),
            Emprise::Peinte { couche, .. } => couche.touche(c),
        }
    }
}

/// Générateur d'une zone ou d'une strate de biome peinte : emprise + préréglage + obstacles + terrain.
pub struct Generateur<'a> {
    zone: Emprise<'a>,
    prereglage: &'a Prereglage,
    obstacles: &'a Obstacles,
    terrain: &'a dyn Terrain,
    /// Pinceaux de la couche du préréglage qui touchent la zone (ordre de la carte gardé).
    pinceaux: Vec<&'a PinceauDensite>,
    tirages_par_cellule: u32,
    espacement_max_cm: i32,
    graine_bosquets: u64,
    neige: Option<NeigeAltitude>,
}

impl<'a> Generateur<'a> {
    /// Prépare la génération. Valide le préréglage (donnée non fiable).
    pub fn new(
        zone: &'a Zone,
        prereglage: &'a Prereglage,
        obstacles: &'a Obstacles,
        terrain: &'a dyn Terrain,
    ) -> Result<Self, ErreurVegetation> {
        Self::avec_emprise(Emprise::Zone(zone), prereglage, obstacles, terrain)
    }

    /// Prépare la génération d'une strate de biome peinte : la densité suit l'image `couche` (0 à 1) multipliée par
    /// `densite` (0 à 1). `id` entre dans l'identifiant des instances (voir [`crate::biome::id_strate`]).
    pub fn peint(
        id: u32,
        graine: u64,
        densite: f32,
        couche: &'a CoucheDensite,
        prereglage: &'a Prereglage,
        obstacles: &'a Obstacles,
        terrain: &'a dyn Terrain,
    ) -> Result<Self, ErreurVegetation> {
        if !(densite.is_finite() && (0.0..=1.0).contains(&densite)) {
            return Err(ErreurVegetation::Parametre {
                champ: "densite",
                valeur: densite,
            });
        }
        let boite = couche.boite().unwrap_or(Boite {
            min: [0.0, 0.0],
            max: [0.0, 0.0],
        });
        let emprise = Emprise::Peinte {
            id,
            graine,
            densite,
            couche,
            boite,
        };
        Self::avec_emprise(emprise, prereglage, obstacles, terrain)
    }

    fn avec_emprise(
        zone: Emprise<'a>,
        prereglage: &'a Prereglage,
        obstacles: &'a Obstacles,
        terrain: &'a dyn Terrain,
    ) -> Result<Self, ErreurVegetation> {
        prereglage.valider()?;
        // Biome peint : la densité globale éclaircit après l'espacement (voir `generer_cellule`), sinon une forêt
        // déjà saturée par l'espacement ne change presque pas.
        let densite_tirages = match zone {
            Emprise::Zone(z) => z.densite,
            Emprise::Peinte { .. } => 1.0,
        };
        let tirages = (prereglage.densite_ha * densite_tirages * SURFACE_CELLULE_HA).ceil() as u32;
        let graine = zone.graine();
        Ok(Self {
            zone,
            prereglage,
            obstacles,
            terrain,
            pinceaux: Vec::new(),
            tirages_par_cellule: tirages.min(MAX_INSTANCES_CELLULE as u32),
            espacement_max_cm: (prereglage.espacement_max_m() * 100.0).round() as i32,
            graine_bosquets: combiner(graine, 0x0B05_CE75),
            neige: None,
        })
    }

    /// Neige d'altitude : les plantes s'arrêtent sous la neige (biome réglé « s'arrête sous la neige »).
    pub fn avec_neige(mut self, neige: Option<NeigeAltitude>) -> Self {
        self.neige = neige;
        self
    }

    /// Ajoute les pinceaux de densité de la carte. Seuls comptent ceux de la couche du préréglage qui touchent la
    /// zone (ou la marge d'espacement autour). Sans pinceau, le résultat est exactement celui de la V1.
    pub fn avec_pinceaux(mut self, pinceaux: &'a Pinceaux) -> Self {
        let couche = self.prereglage.couche;
        let marge = self.espacement_max_cm as f32 / 100.0 + crate::TAILLE_CELLULE_M;
        let boite = self.zone.boite().agrandie(marge);
        self.pinceaux = pinceaux
            .tous()
            .iter()
            .filter(|p| p.couche == couche && p.boite().recoupe(&boite))
            .collect();
        self
    }

    /// Tirages par cellule (au plus [`MAX_INSTANCES_CELLULE`]).
    pub fn tirages_par_cellule(&self) -> u32 {
        self.tirages_par_cellule
    }

    /// Cellules à calculer pour couvrir la zone.
    pub fn cellules(&self) -> std::vec::IntoIter<Cellule> {
        match &self.zone {
            Emprise::Zone(z) => z.cellules().collect::<Vec<_>>().into_iter(),
            Emprise::Peinte { couche, .. } => couche.cellules().into_iter(),
        }
    }

    fn choisir_espece(&self, u: f32, t: f32) -> usize {
        let especes = &self.prereglage.especes;
        let melange = |e: &Espece| e.poids_coeur * t + e.poids_lisiere * (1.0 - t);
        let somme: f32 = especes.iter().map(melange).sum();
        let poids: &dyn Fn(&Espece) -> f32 = if somme > 0.0 {
            &melange
        } else {
            &|e: &Espece| e.poids_coeur
        };
        let total: f32 = especes.iter().map(poids).sum();
        let mut cible = u * total;
        let mut dernier = 0;
        for (i, e) in especes.iter().enumerate() {
            let w = poids(e);
            if w > 0.0 {
                if cible < w {
                    return i;
                }
                cible -= w;
                dernier = i;
            }
        }
        dernier
    }

    /// Évalue un tirage. `None` : hors du filtre (tirage d'une cellule voisine, trop loin pour compter).
    fn evaluer(
        &self,
        cellule: Cellule,
        rang: u16,
        obst: &ObstaclesLocaux<'_>,
        pinceaux: &[&PinceauDensite],
        filtre: Option<[i32; 4]>,
    ) -> Option<Result<Candidat, Motif>> {
        // Ordre des tirages fixé par VERSION_ALGORITHME : ne pas le changer sans changer la version.
        let graine = combiner(
            combiner(
                combiner(self.zone.graine(), u64::from(cellule.x as u32)),
                u64::from(cellule.z as u32),
            ),
            u64::from(rang),
        );
        let mut a = Alea::new(graine);
        let [ox, oz] = cellule.origine_cm();
        let x_cm = ox + (a.suivant() % CM_PAR_CELLULE as u64) as i32;
        let z_cm = oz + (a.suivant() % CM_PAR_CELLULE as u64) as i32;
        let priorite = a.suivant();
        let u_densite = a.unite();
        let u_espece = a.unite();
        let u_echelle = a.unite();
        let angles = a.suivant();
        let u_inclinaison = a.unite();
        if let Some([x0, z0, x1, z1]) = filtre
            && (x_cm < x0 || x_cm >= x1 || z_cm < z0 || z_cm >= z1)
        {
            return None;
        }
        let tirage = Tirage {
            x_cm,
            z_cm,
            u_densite,
            u_espece,
            u_echelle,
            angles,
            u_inclinaison,
        };
        Some(
            self.retenir(cellule, rang, &tirage, &mut a, obst, pinceaux)
                .map(|instance| {
                    let e = &self.prereglage.especes[usize::from(instance.espece)];
                    Candidat {
                        instance,
                        priorite,
                        espacement_cm: (e.espacement_m * 100.0).round() as i64,
                    }
                }),
        )
    }

    /// Filtres d'un tirage (zone, bosquets, lisière, pinceaux, exclusions, mer, sol dur, pente, altitude, neige),
    /// puis l'instance. `a` ne sert qu'à la neige (tirage en plus, après les autres : ordre de la V1 gardé).
    fn retenir(
        &self,
        cellule: Cellule,
        rang: u16,
        tirage: &Tirage,
        a: &mut Alea,
        obst: &ObstaclesLocaux<'_>,
        pinceaux: &[&PinceauDensite],
    ) -> Result<Instance, Motif> {
        let &Tirage {
            x_cm,
            z_cm,
            u_densite,
            u_espece,
            u_echelle,
            angles,
            u_inclinaison,
        } = tirage;
        let p = [x_cm as f32 / 100.0, z_cm as f32 / 100.0];
        // t = 0 au bord, 1 au cœur (au-delà de la bande de lisière). Biome peint : la lisière suit l'image de
        // densité (fondu du pinceau), t vaut la densité peinte.
        let t = match &self.zone {
            Emprise::Zone(zone) => {
                if !zone.polygone.contient(p) {
                    return Err(Motif::HorsZone);
                }
                if zone.lisiere_m > 0.0 {
                    (zone.polygone.distance_bord(p) / zone.lisiere_m).min(1.0)
                } else {
                    1.0
                }
            }
            Emprise::Peinte { couche, .. } => {
                let f = couche.facteur_cm(x_cm, z_cm);
                if f <= 0.0 {
                    return Err(Motif::HorsZone);
                }
                f
            }
        };
        let b = &self.prereglage.bosquets;
        let f_bosquets = if b.clairieres > 0.0 {
            let v = bosquets(self.graine_bosquets, p[0], p[1], b.echelle_m);
            let s = ((v - b.clairieres) / 0.12 + 0.5).clamp(0.0, 1.0);
            let s = s * s * (3.0 - 2.0 * s);
            b.densite_clairiere + (1.0 - b.densite_clairiere) * s
        } else {
            1.0
        };
        let f_lisiere = match self.zone {
            Emprise::Zone(_) => 0.35 + 0.65 * t,
            Emprise::Peinte { .. } => t,
        };
        // Produit dans l'ordre de la carte ; un pinceau loin du point vaut exactement 1 (sans effet sur l'arrondi).
        let f_pinceaux = pinceaux.iter().fold(1.0, |f, pc| f * pc.facteur_en(p));
        if u_densite >= f_bosquets * f_lisiere * f_pinceaux {
            return Err(Motif::Densite);
        }
        let i_espece = self.choisir_espece(u_espece, t);
        let e = &self.prereglage.especes[i_espece];
        if let Some(m) = obst.exclut(p, e.sorte) {
            return Err(m);
        }
        let altitude = self.terrain.altitude(p[0], p[1]);
        if altitude < self.obstacles.niveau_mer_m {
            return Err(Motif::Mer);
        }
        if self.terrain.sol_dur(p[0], p[1]) {
            return Err(Motif::SolDur);
        }
        let pente = self.terrain.pente(p[0], p[1]);
        if pente.is_nan() || pente > e.pente_max {
            return Err(Motif::Pente);
        }
        if !(altitude >= e.altitude_min_m && altitude <= e.altitude_max_m) {
            return Err(Motif::Altitude);
        }
        // Tirage en plus, seulement avec la neige (les zones V1 / V2 gardent exactement leurs tirages).
        if let Some(n) = &self.neige
            && a.unite() < n.couverture(altitude, pente)
        {
            return Err(Motif::Neige);
        }
        let echelle = 1.0 + e.variation_echelle * (2.0 * u_echelle - 1.0);
        let facteur_inclinaison = match e.sorte {
            Sorte::Arbre => {
                if pente > 0.35 {
                    1.0
                } else {
                    0.0
                }
            }
            Sorte::Arbuste | Sorte::Herbe => pente.min(1.0),
        };
        let instance = Instance {
            id: IdInstance {
                zone: self.zone.id(),
                cellule,
                rang,
            },
            espece: i_espece as u16,
            catalogue: e.catalogue,
            x_cm,
            z_cm,
            altitude_m: altitude,
            echelle_milliemes: (echelle * 1000.0).round() as u16,
            rotation: (angles & 0xFFFF) as u16,
            inclinaison_mrad: (f32::from(e.inclinaison_max_mrad) * facteur_inclinaison * u_inclinaison)
                .round() as u16,
            inclinaison_direction: ((angles >> 16) & 0xFFFF) as u16,
        };
        Ok(instance)
    }

    /// Herbe dense (V5, étape N3-4) : une case de `pas_m` × `pas_m` m par tirage, point tiré au hasard dans la case,
    /// sur les cases de chaque cellule dont le point tombe dans `boite` (bord min compris, bord max exclu). Mêmes
    /// filtres que [`Self::generer_cellule`] (densité peinte, bosquets, pinceaux, exclusions, pente, altitude,
    /// neige), mais **sans règle d'espacement** : la grille espace déjà les touffes, et le coût reste linéaire.
    /// Le pas est borné entre [`PAS_GRILLE_MIN_M`] et [`PAS_GRILLE_MAX_M`] (rang d'une case < 2^16).
    ///
    /// Déterministe (graine de l'emprise + cellule + rang de la case) : deux boîtes qui se touchent ne donnent
    /// jamais deux fois la même touffe. Identifiants : même zone que les tirages de [`Self::generer_cellule`], rang
    /// = rang de la case (espace à part : ne pas mélanger les deux sorties dans un même ensemble d'identifiants).
    pub fn generer_grille(&self, boite: Boite, pas_m: f32) -> (Vec<Instance>, Bilan) {
        let mut bilan = Bilan::default();
        let mut sortie = Vec::new();
        let pas_m = if pas_m.is_finite() {
            pas_m.clamp(PAS_GRILLE_MIN_M, PAS_GRILLE_MAX_M)
        } else {
            PAS_GRILLE_MAX_M
        };
        let pas_cm = (pas_m * 100.0).round() as i32;
        // Cases par côté de cellule (la dernière peut dépasser : son point est ramené dans la cellule).
        let n = (CM_PAR_CELLULE + pas_cm - 1) / pas_cm;
        bilan.tirages = (n * n) as u32;
        let (bx0, bz0) = (
            (boite.min[0] * 100.0).floor() as i32,
            (boite.min[1] * 100.0).floor() as i32,
        );
        let (bx1, bz1) = (
            (boite.max[0] * 100.0).floor() as i32,
            (boite.max[1] * 100.0).floor() as i32,
        );
        if bx1 <= bx0 || bz1 <= bz0 {
            return (sortie, bilan);
        }
        for cellule in crate::zone::cellules_de(boite) {
            if !self.zone.touche(cellule) {
                continue;
            }
            let [ox, oz] = cellule.origine_cm();
            // Cases dont le point peut tomber dans la boîte.
            let i0 = ((bx0 - ox).div_euclid(pas_cm)).clamp(0, n);
            let i1 = ((bx1 - ox).div_euclid(pas_cm) + 1).clamp(0, n);
            let j0 = ((bz0 - oz).div_euclid(pas_cm)).clamp(0, n);
            let j1 = ((bz1 - oz).div_euclid(pas_cm) + 1).clamp(0, n);
            if i0 >= i1 || j0 >= j1 {
                continue;
            }
            let obst = self
                .obstacles
                .locaux((-1..=1).flat_map(|dz| (-1..=1).map(move |dx| cellule.decalee(dx, dz))));
            let region = cellule.boite();
            let pinceaux: Vec<&PinceauDensite> = self
                .pinceaux
                .iter()
                .copied()
                .filter(|p| p.boite().recoupe(&region))
                .collect();
            let graine_cellule = combiner(
                combiner(
                    combiner(self.zone.graine(), SEL_GRILLE),
                    u64::from(cellule.x as u32),
                ),
                u64::from(cellule.z as u32),
            );
            for j in j0..j1 {
                for i in i0..i1 {
                    let rang = (j * n + i) as u16;
                    let mut a = Alea::new(combiner(graine_cellule, u64::from(rang)));
                    let dx = (a.unite() * pas_cm as f32) as i32;
                    let dz = (a.unite() * pas_cm as f32) as i32;
                    let x_cm = ox + (i * pas_cm + dx).min(CM_PAR_CELLULE - 1);
                    let z_cm = oz + (j * pas_cm + dz).min(CM_PAR_CELLULE - 1);
                    if x_cm < bx0 || x_cm >= bx1 || z_cm < bz0 || z_cm >= bz1 {
                        continue;
                    }
                    let tirage = Tirage {
                        x_cm,
                        z_cm,
                        u_densite: a.unite(),
                        u_espece: a.unite(),
                        u_echelle: a.unite(),
                        angles: a.suivant(),
                        u_inclinaison: a.unite(),
                    };
                    // Densité globale du biome peint : éclaircit après les filtres, comme `generer_cellule`.
                    let u_global = a.unite();
                    let eclaircie =
                        matches!(self.zone, Emprise::Peinte { densite, .. } if u_global >= densite);
                    match self.retenir(cellule, rang, &tirage, &mut a, &obst, &pinceaux) {
                        Err(m) => bilan.refus[m as usize] += 1,
                        Ok(_) if eclaircie => bilan.refus[Motif::Densite as usize] += 1,
                        Ok(instance) => sortie.push(instance),
                    }
                }
            }
        }
        bilan.gardees = sortie.len() as u32;
        (sortie, bilan)
    }

    /// Calcule une cellule seule. Instances rangées par rang de tirage.
    pub fn generer_cellule(&self, cellule: Cellule) -> (Vec<Instance>, Bilan) {
        let mut bilan = Bilan::default();
        if !self.zone.touche(cellule) {
            return (Vec::new(), bilan);
        }
        let r = self.espacement_max_cm;
        let [ox, oz] = cellule.origine_cm();
        let filtre = [ox - r, oz - r, ox + CM_PAR_CELLULE + r, oz + CM_PAR_CELLULE + r];
        let obst = self
            .obstacles
            .locaux((-1..=1).flat_map(|dz| (-1..=1).map(move |dx| cellule.decalee(dx, dz))));
        // Pinceaux qui touchent la région des tirages évalués (cellule + marge d'espacement).
        let region = Boite {
            min: [filtre[0] as f32 / 100.0, filtre[1] as f32 / 100.0],
            max: [filtre[2] as f32 / 100.0, filtre[3] as f32 / 100.0],
        };
        let pinceaux: Vec<&PinceauDensite> = self
            .pinceaux
            .iter()
            .copied()
            .filter(|p| p.boite().recoupe(&region))
            .collect();
        let mut centre = Vec::new();
        let mut voisins = Vec::new();
        for dz in -1..=1 {
            for dx in -1..=1 {
                let c = cellule.decalee(dx, dz);
                let est_centre = dx == 0 && dz == 0;
                if !est_centre && !self.zone.touche(c) {
                    continue;
                }
                for rang in 0..self.tirages_par_cellule {
                    match self.evaluer(c, rang as u16, &obst, &pinceaux, (!est_centre).then_some(filtre)) {
                        Some(Ok(cand)) if est_centre => centre.push(cand),
                        Some(Ok(cand)) => voisins.push(cand),
                        Some(Err(m)) if est_centre => bilan.refus[m as usize] += 1,
                        None | Some(Err(_)) => {}
                    }
                }
            }
        }
        bilan.tirages = self.tirages_par_cellule;
        let mut sortie = Vec::with_capacity(centre.len());
        for c in &centre {
            let cle = c.cle();
            if centre
                .iter()
                .chain(&voisins)
                .any(|o| o.cle() > cle && c.trop_pres(o))
            {
                bilan.espacement += 1;
            } else if let Emprise::Peinte { densite, .. } = self.zone
                && crate::hachage::unite(combiner(c.priorite, 0xEC1A_1C1E)) >= densite
            {
                bilan.refus[Motif::Densite as usize] += 1;
            } else {
                sortie.push(c.instance);
            }
        }
        bilan.gardees = sortie.len() as u32;
        (sortie, bilan)
    }

    /// Calcule toute la zone, cellule par cellule.
    pub fn generer_zone(&self) -> (Vec<Instance>, Bilan) {
        let mut tout = Vec::new();
        let mut bilan = Bilan::default();
        for c in self.cellules() {
            let (i, b) = self.generer_cellule(c);
            tout.extend(i);
            bilan.ajouter(&b);
        }
        (tout, bilan)
    }
}

//! Heure du jour dans l'éditeur (cycle jour / nuit, lot 3d, `mcf/docs/ambiance.md` § Étape 3).
//!
//! Section « Heure du jour » de la fenêtre Météo. Le cycle est **coupé par défaut** : soleil fixe d'après-midi
//! (38°, sud-ouest), exposition de plein jour, comme avant. Cycle actif :
//! - l'éditeur insère [`HeureDuMonde`] (le moteur ne possède pas l'horloge : ici, c'est le curseur) et la fait
//!   avancer à la vitesse choisie (1 = règle du jeu, 1 jour en 48 min réelles) ;
//! - le soleil de l'éditeur reçoit [`SoleilDuCycle`], une lune ([`LuneDuCycle`], [`DISQUE_LUNE`]) et le ciel étoilé
//!   ([`EtoilesDuCycle`], vue 3D seulement) apparaissent, la caméra 3D reçoit [`NuitLisibleDuCycle`] (exposition
//!   du cycle, plancher bleuté du ciel de nuit, exposition de nuit plafonnée : on voit le relief hors des villes).
//!
//! Couper le cycle remet le soleil fixe et l'exposition de plein jour, et retire la lune et les étoiles.
//! La météo garde la main sur la force du soleil : sous les nuages, elle baisse `soleil_lux` et `lune_lux` de
//! [`ReglagesLumiereCycle`] (voir `meteo::soleil`).
//!
//! `MCF_HEURE` (variable d'environnement, ex. `21.5` ou `21,5`) : cycle actif dès le lancement, à cette heure, en
//! pause (captures par le pilotage `--remote`). `MCF_JOUR` : jour de l'année (0 à 364, 79 = 21 mars).
//! `MCF_BRUME` (avec `MCF_HEURE`, ex. `0.25`) : case « Brume haute qualité » cochée dès le lancement, à cette
//! densité relative (planches de densité).

use bevy::{camera::Exposure, camera::visibility::RenderLayers, light::CascadeShadowConfig, prelude::*};
use bevy_egui::egui;
use mcf_ambiance::cycle::{
    EtatCycle, HeureDuMonde, ReglagesCycle, calculer,
    etoiles::EtoilesDuCycle,
    lever_coucher,
    lumiere::{PointEtalonnage, ReglagesEtalonnage, ReglagesLumiereCycle},
    rendu::{
        DISQUE_LUNE, EtalonnageDuCycle, ExpositionDuCycle, LuneDuCycle, NuitLisibleDuCycle, SoleilDuCycle,
    },
};

use super::{COUCHE_3D, camera::Vue};

/// Heures du jeu par seconde réelle à la vitesse 1 (règle du jeu : 1 jour = 48 min réelles).
pub const HEURES_PAR_SECONDE_JEU: f64 = 24.0 / (48.0 * 60.0);
/// Vitesse maximale du curseur (× règle du jeu) : 500 = un jour en moins de 6 s.
pub const VITESSE_MAX: f32 = 500.0;

/// Marque le soleil de l'éditeur (posé par `preparer`).
#[derive(Component, Debug, Default, Clone, Copy)]
pub struct SoleilEditeur;

/// État de la section « Heure du jour ».
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct PanneauHeure {
    /// Cycle jour / nuit actif. Coupé : soleil fixe d'après-midi.
    pub actif: bool,
    /// Heure montrée (gardée quand le cycle est coupé, reprise quand il revient).
    pub heure: HeureDuMonde,
    /// Vitesse en multiple de la règle du jeu, dans [0, [`VITESSE_MAX`]].
    pub vitesse: f32,
    /// Heure figée.
    pub pause: bool,
    /// Brume volumétrique (réglage Haut de `QualiteAmbiance`, lot 3e), avec le cycle seulement. Coupée par défaut.
    pub brume_haute: bool,
    /// Densité de la nappe de brume, relative à la nappe de vallée de la démo `aube`, dans
    /// [[`DENSITE_BRUME_MIN`], [`DENSITE_BRUME_MAX`]] (voir `brume_editeur::densite_nappe`).
    pub densite_brume: f32,
}

/// Densité relative de la brume par défaut : 0,4 × la nappe de la démo, brume légère du matin où la ville reste
/// lisible (exe 2, densité 1,0 : trop dense à 6 h 45). Elle est ensuite multipliée par le facteur de la météo
/// (1 sans vent, ≈ 0,8 par temps clair, 0 en tempête) et par `BrumeDuMatin` (≈ 1 à 6 h 45, 0 après ≈ 9 h).
/// Valeur décidée par Boss le 2026-12-12 (Aroun : « mets une valeur logique »).
pub const DENSITE_BRUME_DEFAUT: f32 = 0.4;
/// Bornes du curseur de densité relative.
pub const DENSITE_BRUME_MIN: f32 = 0.05;
pub const DENSITE_BRUME_MAX: f32 = 1.5;

impl Default for PanneauHeure {
    fn default() -> Self {
        Self {
            actif: false,
            heure: HeureDuMonde::default(),
            vitesse: 1.0,
            pause: true,
            brume_haute: false,
            densite_brume: DENSITE_BRUME_DEFAUT,
        }
    }
}

impl PanneauHeure {
    /// Heures du jeu à ajouter pour `secondes` réelles (0 en pause, cycle coupé ou vitesse non finie).
    pub fn avance_h(&self, secondes: f64) -> f64 {
        if !self.actif || self.pause || !self.vitesse.is_finite() || !secondes.is_finite() {
            return 0.0;
        }
        f64::from(self.vitesse.clamp(0.0, VITESSE_MAX)) * HEURES_PAR_SECONDE_JEU * secondes.max(0.0)
    }
}

pub struct HeurePlugin;

impl Plugin for HeurePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<mcf_ambiance::McfAmbiancePlugin>() {
            app.add_plugins(mcf_ambiance::McfAmbiancePlugin);
        }
        app.init_resource::<PanneauHeure>()
            .add_systems(
                OnEnter(crate::moteur::Module::Carte),
                heure_de_depart.in_set(crate::moteur::Preparation::Principale),
            )
            .add_systems(
                Update,
                (
                    avancer,
                    synchroniser,
                    super::brume_editeur::regler,
                    super::brume_editeur::nappe,
                )
                    .chain()
                    .in_set(crate::moteur::CARTE),
            );
    }
}

/// Nombre décimal écrit avec un point ou une virgule.
fn lire_nombre(texte: &str) -> Option<f32> {
    texte
        .trim()
        .replace(',', ".")
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

/// `MCF_ETALONNAGE` (essai à l'écran, sans recompiler) : courbe d'étalonnage `h,ev,temp,teinte,sat,contraste;…`
/// (points triés par hauteur du soleil, au plus 32). Texte invalide : `None` (la courbe par défaut reste).
fn lire_etalonnage(texte: &str) -> Option<ReglagesEtalonnage> {
    let mut courbe = Vec::new();
    for point in texte.split(';').filter(|p| !p.trim().is_empty()) {
        let v: Vec<f32> = point.split(',').map(lire_nombre).collect::<Option<_>>()?;
        let [h, ev, t, n, s, c] = v[..] else {
            return None;
        };
        if courbe
            .last()
            .is_some_and(|p: &PointEtalonnage| p.hauteur_soleil_deg >= h)
            || courbe.len() >= 32
        {
            return None;
        }
        courbe.push(PointEtalonnage {
            hauteur_soleil_deg: h,
            exposition_ev: ev,
            temperature: t,
            teinte: n,
            saturation: s,
            contraste: c,
        });
    }
    (!courbe.is_empty()).then_some(ReglagesEtalonnage { courbe })
}

/// `MCF_HEURE` et `MCF_JOUR` : cycle actif dès le lancement, en pause. `MCF_ETALONNAGE` : [`lire_etalonnage`].
fn heure_de_depart(mut commandes: Commands, mut panneau: ResMut<PanneauHeure>, reglages: Res<ReglagesCycle>) {
    if let Some(e) = std::env::var("MCF_ETALONNAGE")
        .ok()
        .as_deref()
        .and_then(lire_etalonnage)
    {
        commandes.insert_resource(e);
    }
    let Some(h) = std::env::var("MCF_HEURE").ok().as_deref().and_then(lire_nombre) else {
        return;
    };
    panneau.actif = true;
    panneau.pause = true;
    panneau.heure.heure = h.rem_euclid(24.0);
    if let Some(j) = std::env::var("MCF_JOUR").ok().as_deref().and_then(lire_nombre) {
        let par_an = reglages.jours_par_an.max(1);
        panneau.heure.jour = (j.max(0.0) as u32).min(par_an - 1);
    }
    panneau.heure = panneau.heure.normalisee();
    if let Some(d) = std::env::var("MCF_BRUME").ok().as_deref().and_then(lire_nombre) {
        panneau.brume_haute = true;
        panneau.densite_brume = d.clamp(DENSITE_BRUME_MIN, DENSITE_BRUME_MAX);
    }
}

fn avancer(temps: Res<Time>, mut panneau: ResMut<PanneauHeure>) {
    let pas = panneau.avance_h(temps.delta_secs_f64());
    if pas > 0.0 {
        panneau.heure.avancer(pas);
    }
}

/// Soleil de l'éditeur (ses cascades d'ombre servent aussi à la lune, qui porte les ombres la nuit).
type Soleils<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut DirectionalLight,
        &'static mut Transform,
        Option<&'static CascadeShadowConfig>,
        Has<SoleilDuCycle>,
    ),
    (With<SoleilEditeur>, Without<LuneDuCycle>),
>;

/// Pose ou retire tout ce que le cycle demande, et recopie l'heure du panneau dans [`HeureDuMonde`].
#[allow(clippy::too_many_arguments)]
fn synchroniser(
    mut commandes: Commands,
    panneau: Res<PanneauHeure>,
    heure: Option<ResMut<HeureDuMonde>>,
    reglages_lumiere: Res<ReglagesLumiereCycle>,
    mut soleils: Soleils,
    lunes: Query<Entity, With<LuneDuCycle>>,
    etoiles: Query<Entity, With<EtoilesDuCycle>>,
    mut cameras: Query<(
        Entity,
        &Vue,
        Has<NuitLisibleDuCycle>,
        &mut Exposure,
        Option<&mut bevy::light::AtmosphereEnvironmentMapLight>,
    )>,
) {
    if panneau.actif {
        match heure {
            Some(mut h) => {
                h.set_if_neq(panneau.heure);
            }
            None => commandes.insert_resource(panneau.heure),
        }
        let mut cascades = None;
        for (entite, _, _, config, marque) in &soleils {
            cascades = cascades.or(config.cloned());
            if !marque {
                commandes.entity(entite).insert(SoleilDuCycle);
            }
        }
        if lunes.is_empty() {
            let mut lune = commandes.spawn((
                Name::new("Lune"),
                DirectionalLight {
                    illuminance: 0.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                DISQUE_LUNE,
                LuneDuCycle,
            ));
            if let Some(c) = cascades {
                lune.insert(c);
            }
        }
        if etoiles.is_empty() {
            // Vue 3D seulement : le Plan est orthographique, des quads « à l'infini » n'y ont pas de sens.
            commandes.spawn((EtoilesDuCycle, RenderLayers::layer(COUCHE_3D)));
        }
        for (entite, vue, marque, _, _) in &mut cameras {
            if *vue == Vue::Perspective && !marque {
                commandes
                    .entity(entite)
                    .insert((NuitLisibleDuCycle, EtalonnageDuCycle));
            }
        }
        return;
    }
    // Cycle coupé : rien à faire s'il n'a jamais tourné ou s'il est déjà défait.
    if heure.is_none() && lunes.is_empty() && etoiles.is_empty() {
        return;
    }
    commandes.remove_resource::<HeureDuMonde>();
    for (entite, mut lumiere, mut transform, _, marque) in &mut soleils {
        if marque {
            commandes.entity(entite).remove::<SoleilDuCycle>();
        }
        lumiere.illuminance = reglages_lumiere.soleil_lux;
        lumiere.color = Color::WHITE;
        lumiere.shadow_maps_enabled = true;
        transform.rotation = super::soleil(super::HAUTEUR_SOLEIL_DEG, super::AZIMUT_SOLEIL_DEG);
    }
    for e in lunes.iter().chain(etoiles.iter()) {
        commandes.entity(e).despawn();
    }
    for (entite, _, marque, mut exposition, ciel) in &mut cameras {
        if marque {
            commandes
                .entity(entite)
                .remove::<(
                    NuitLisibleDuCycle,
                    ExpositionDuCycle,
                    EtalonnageDuCycle,
                    AmbientLight,
                )>()
                .insert(bevy::render::view::ColorGrading::default());
            *exposition = Exposure::SUNLIGHT;
            // Le cycle baisse la lumière du ciel sous l'horizon (E6-3) : retour à la valeur de Bevy.
            if let Some(mut ciel) = ciel {
                ciel.intensity = 1.0;
            }
        }
    }
}

/// `13 h 05`.
pub fn libelle_heure(heure: f32) -> String {
    let minutes = (f64::from(heure.clamp(0.0, 24.0)) * 60.0).round() as u32 % (24 * 60);
    format!("{} h {:02}", minutes / 60, minutes % 60)
}

/// Date d'un jour de l'année (0 = 1er janvier) pour une année de 365 jours, sinon « jour N ».
pub fn libelle_jour(jour_de_l_annee: u32, jours_par_an: u32) -> String {
    const MOIS: [(&str, u32); 12] = [
        ("janvier", 31),
        ("février", 28),
        ("mars", 31),
        ("avril", 30),
        ("mai", 31),
        ("juin", 30),
        ("juillet", 31),
        ("août", 31),
        ("septembre", 30),
        ("octobre", 31),
        ("novembre", 30),
        ("décembre", 31),
    ];
    if jours_par_an != 365 {
        return format!("jour {jour_de_l_annee}");
    }
    let mut reste = jour_de_l_annee % 365;
    for (nom, jours) in MOIS {
        if reste < jours {
            return format!("{} {nom}", reste + 1);
        }
        reste -= jours;
    }
    format!("jour {jour_de_l_annee}")
}

/// Phase de la lune en mots (0 = nouvelle, 0,5 = pleine).
fn libelle_phase(phase: f32) -> &'static str {
    match (phase.rem_euclid(1.0) * 8.0).round() as u32 % 8 {
        0 => "nouvelle lune",
        1 => "premier croissant",
        2 => "premier quartier",
        3 => "gibbeuse croissante",
        4 => "pleine lune",
        5 => "gibbeuse décroissante",
        6 => "dernier quartier",
        _ => "dernier croissant",
    }
}

/// Part éclairée du disque sous laquelle la lune ne se voit pas à l'œil dans le ciel du jeu (fin croissant).
const LUNE_ECLAIREE_MIN: f32 = 0.05;

/// Ligne « Lune visible » du panneau (C-2026-12-18-E5) : dit pourquoi la lune ne se voit pas, et quand elle se
/// lève. Depuis C-2026-12-19-E9, la lune est celle du vrai ciel de l'année `annee_reelle` (2026 par défaut) : les
/// phases suivent le calendrier réel, et la lune se voit aussi les nuits d'été.
pub fn libelle_lune_visible(h: HeureDuMonde, reglages: &ReglagesCycle, e: &EtatCycle) -> String {
    if e.eclairement_lune < LUNE_ECLAIREE_MIN {
        return format!(
            "non : nouvelle lune ({:.0} % éclairée)",
            e.eclairement_lune * 100.0
        );
    }
    if e.lune.hauteur_deg < 0.0 {
        return match prochain_lever_lune(h, reglages) {
            Some(lever) if lever.jour == h.normalisee().jour => {
                format!("non : sous l'horizon, lever à {}", libelle_heure(lever.heure))
            }
            Some(lever) => format!(
                "non : sous l'horizon, lever demain à {}",
                libelle_heure(lever.heure)
            ),
            None => "non : sous l'horizon".into(),
        };
    }
    if e.soleil.hauteur_deg > 0.0 {
        return "levée, mais cachée par le ciel de jour".into();
    }
    "oui".into()
}

/// Heure du prochain lever de la lune dans les 26 h qui suivent `h` (pas de 5 min). `None` : pas de lever.
pub fn prochain_lever_lune(h: HeureDuMonde, reglages: &ReglagesCycle) -> Option<HeureDuMonde> {
    const PAS_H: f64 = 5.0 / 60.0;
    let mut t = h.normalisee();
    let mut levee = calculer(&t, reglages).lune.hauteur_deg >= 0.0;
    for _ in 0..(26 * 12) {
        t.avancer(PAS_H);
        let maintenant = calculer(&t, reglages).lune.hauteur_deg >= 0.0;
        if maintenant && !levee {
            return Some(t);
        }
        levee = maintenant;
    }
    None
}

/// Section « Heure du jour » de la fenêtre Météo.
pub fn section(
    ui: &mut egui::Ui,
    panneau: &mut PanneauHeure,
    reglages: &ReglagesCycle,
    etat: Option<&EtatCycle>,
) {
    ui.label(egui::RichText::new("Heure du jour").strong());
    ui.checkbox(&mut panneau.actif, "Cycle jour / nuit")
        .on_hover_text(
            "Soleil, lune, étoiles et exposition suivent l'heure. Coupé : soleil fixe d'après-midi (38°, \
             sud-ouest), exposition de plein jour.",
        );
    if !panneau.actif {
        return;
    }
    let par_an = reglages.jours_par_an.max(1);
    let mut h = panneau.heure.normalisee();
    let mut heure = h.heure;
    let format_heure = |v: f64| libelle_heure(v as f32);
    let lire_heure = |t: &str| {
        let (a, b) = t.split_once('h').unwrap_or((t, "0"));
        let heures = lire_nombre(a)?;
        let minutes = if b.trim().is_empty() { 0.0 } else { lire_nombre(b)? };
        Some(f64::from(heures + minutes / 60.0))
    };
    let options = crate::theme::OptionsCurseur {
        format: Some(&format_heure),
        lecture: Some(&lire_heure),
        ..Default::default()
    };
    if crate::theme::curseur_options(ui, "Heure", &mut heure, 0.0..=23.99, "", options).changed() {
        h.heure = heure;
    }
    let annee = h.jour / par_an;
    let mut jour = h.jour % par_an;
    let format_jour = |v: f64| libelle_jour(v as u32, par_an);
    let options = crate::theme::OptionsCurseur {
        format: Some(&format_jour),
        // « 30 septembre » : plus large que le champ par défaut.
        largeur_valeur: Some(104.0),
        ..Default::default()
    };
    if crate::theme::curseur_options(ui, "Jour", &mut jour, 0..=par_an - 1, "", options)
        .on_hover_text("Saison : hauteur du soleil à midi, heures du lever et du coucher, ciel étoilé.")
        .changed()
    {
        h.jour = annee * par_an + jour;
    }
    if h != panneau.heure.normalisee() {
        panneau.heure = h;
    }
    ui.checkbox(&mut panneau.pause, "pause");
    ui.add_enabled_ui(!panneau.pause, |ui| {
        crate::theme::curseur_options(
            ui,
            "Vitesse",
            &mut panneau.vitesse,
            0.0..=VITESSE_MAX,
            "× jeu",
            crate::theme::OptionsCurseur {
                log: true,
                plus_petit_positif: Some(0.1),
                decimales: Some(1),
                ..Default::default()
            },
        )
        .on_hover_text(
            "1 = règle du jeu : 1 jour en 48 min réelles. 120 = 1 heure de jeu par seconde. 500 = un jour en \
             moins de 6 s.",
        );
    });
    ui.checkbox(&mut panneau.brume_haute, "Brume haute qualité")
        .on_hover_text(
            "Brume volumétrique et rayons du soleil (≈ 1 ms de GPU en plus). La brume du matin se forme après le \
             coucher du soleil et se dissipe dans les 3 h qui suivent le lever : à midi, rien à voir. Coupé : \
             réglage Bas, sans brume volumétrique.",
        );
    ui.add_enabled_ui(panneau.brume_haute, |ui| {
        crate::theme::curseur_options(
            ui,
            "Densité brume",
            &mut panneau.densite_brume,
            DENSITE_BRUME_MIN..=DENSITE_BRUME_MAX,
            "",
            crate::theme::OptionsCurseur { decimales: Some(2), ..Default::default() },
        )
        .on_hover_text(
            "Densité de la brume. 1 = nappe de vallée de la démo (dense). La météo s'y ajoute : pleine par air \
             calme, plus faible avec le vent (rien au-delà de 10 m/s), moitié moins sous la pluie.",
        );
    });
    let mut lignes = Vec::new();
    if let Some(e) = etat {
        lignes.push((
            "Soleil",
            format!(
                "{:+.1}° · azimut {:.0}°",
                e.soleil.hauteur_deg, e.soleil.azimut_deg
            ),
        ));
        lignes.push((
            "Lune",
            format!("{:+.1}° · {}", e.lune.hauteur_deg, libelle_phase(e.phase_lune)),
        ));
        lignes.push(("Lune visible", libelle_lune_visible(h, reglages, e)));
    }
    lignes.push((
        "Soleil : lever, coucher",
        match lever_coucher(h.jour, reglages) {
            Some((lever, coucher)) => format!("{} · {}", libelle_heure(lever), libelle_heure(coucher)),
            None => "soleil toujours levé ou toujours couché".into(),
        },
    ));
    egui::Grid::new("heure_etat")
        .num_columns(2)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            for (nom, valeur) in lignes {
                ui.label(egui::RichText::new(nom).weak());
                ui.monospace(valeur);
                ui.end_row();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C-2026-12-18-E5 : la ligne « Lune visible » dit pourquoi la lune ne se voit pas. Réglages par défaut
    /// (Toulouse, vrai ciel de 2026 : nouvelle lune le 15 juin, pleine lune le 29 juin).
    #[test]
    fn lune_visible_dit_pourquoi() {
        let r = ReglagesCycle::default();
        let ligne = |jour: u32, heure: f32| {
            let h = HeureDuMonde { jour, heure };
            libelle_lune_visible(h, &r, &calculer(&h, &r))
        };
        // Pleine lune d'été (29 juin 2026) : haute à minuit le 30 juin (jour 180).
        assert_eq!(ligne(180, 0.0), "oui");
        // Nouvelle lune (15 juin 2026, jour 165) : invisible.
        assert!(
            ligne(165, 23.0).starts_with("non : nouvelle lune"),
            "{}",
            ligne(165, 23.0)
        );
        // 21 juin, 23 h (retour d'Aroun du 18/12) : premier quartier, encore levé avant son coucher vers minuit.
        assert_eq!(ligne(171, 23.0), "oui");
        // 27 juin, 6 h : lune gibbeuse déjà couchée (coucher vers 3 h).
        let matin = ligne(177, 6.0);
        assert!(matin.starts_with("non : sous l'horizon, lever"), "{matin}");
        // Midi, lune levée : cachée par le ciel de jour.
        let h = (0..24 * 4)
            .map(|k| HeureDuMonde {
                jour: 162,
                heure: k as f32 * 0.25,
            })
            .find(|h| {
                let e = calculer(h, &r);
                e.lune.hauteur_deg > 5.0 && e.soleil.hauteur_deg > 5.0
            });
        if let Some(h) = h {
            assert_eq!(
                libelle_lune_visible(h, &r, &calculer(&h, &r)),
                "levée, mais cachée par le ciel de jour"
            );
        }
    }

    /// Le lever trouvé est bien un passage de l'horizon (sous l'horizon 5 min avant, levée à l'heure dite).
    #[test]
    fn prochain_lever_de_la_lune() {
        let r = ReglagesCycle::default();
        let h = HeureDuMonde {
            jour: 171,
            heure: 23.0,
        };
        let lever = prochain_lever_lune(h, &r).expect("lever dans les 26 h");
        assert!(calculer(&lever, &r).lune.hauteur_deg >= 0.0);
        let mut avant = lever;
        avant.avancer(-5.0 / 60.0);
        assert!(calculer(&avant, &r).lune.hauteur_deg < 0.0);
        let ecart = (f64::from(lever.jour) * 24.0 + f64::from(lever.heure)) - (171.0 * 24.0 + 23.0);
        assert!((0.0..=26.0).contains(&ecart), "{ecart}");
    }

    #[test]
    fn etalonnage_lu_depuis_la_variable() {
        let r = lire_etalonnage("-10,0,0,0,1,1; 0,-0.8,0.05,0.01,1.2,1.1;").expect("courbe");
        assert_eq!(r.courbe.len(), 2);
        assert_eq!(r.courbe[1].exposition_ev, -0.8);
        assert!(lire_etalonnage("0,0,0,0,1,1;-5,0,0,0,1,1").is_none(), "non trié");
        assert!(lire_etalonnage("0,0,0").is_none(), "6 valeurs");
        assert!(lire_etalonnage("a,0,0,0,1,1").is_none());
        assert!(lire_etalonnage("").is_none());
    }

    #[test]
    fn vitesse_du_jeu_un_jour_en_48_minutes() {
        let mut p = PanneauHeure {
            actif: true,
            pause: false,
            ..default()
        };
        assert!((p.avance_h(48.0 * 60.0) - 24.0).abs() < 1e-9);
        p.vitesse = 120.0;
        assert!((p.avance_h(1.0) - 1.0).abs() < 1e-9);
        // Bornes : vitesse folle, pause, cycle coupé, temps non fini.
        p.vitesse = f32::NAN;
        assert_eq!(p.avance_h(1.0), 0.0);
        p.vitesse = 1e9;
        assert!((p.avance_h(1.0) - f64::from(VITESSE_MAX) / 120.0).abs() < 1e-9);
        p.pause = true;
        assert_eq!(p.avance_h(1.0), 0.0);
        p.pause = false;
        p.actif = false;
        assert_eq!(p.avance_h(1.0), 0.0);
        p.actif = true;
        assert_eq!(p.avance_h(f64::INFINITY), 0.0);
        assert_eq!(p.avance_h(-3.0), 0.0);
    }

    #[test]
    fn libelles() {
        assert_eq!(libelle_heure(13.083_333), "13 h 05");
        assert_eq!(libelle_heure(0.0), "0 h 00");
        assert_eq!(libelle_heure(23.999), "0 h 00");
        assert_eq!(libelle_heure(f32::NAN), "0 h 00");
        assert_eq!(libelle_jour(0, 365), "1 janvier");
        assert_eq!(libelle_jour(79, 365), "21 mars");
        assert_eq!(libelle_jour(364, 365), "31 décembre");
        assert_eq!(libelle_jour(12, 360), "jour 12");
        assert_eq!(libelle_phase(0.5), "pleine lune");
        assert_eq!(libelle_phase(0.99), "nouvelle lune");
        assert_eq!(lire_nombre("21,5"), Some(21.5));
        assert_eq!(lire_nombre("nan"), None);
    }

    fn app_de_test() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.init_resource::<PanneauHeure>()
            .init_resource::<ReglagesLumiereCycle>()
            .add_systems(Update, synchroniser);
        let soleil = app
            .world_mut()
            .spawn((
                SoleilEditeur,
                DirectionalLight::default(),
                CascadeShadowConfig::default(),
                Transform::default(),
            ))
            .id();
        let camera = app.world_mut().spawn((Vue::Perspective, Exposure::SUNLIGHT)).id();
        app.world_mut().spawn((Vue::Plan, Exposure::SUNLIGHT));
        (app, soleil, camera)
    }

    #[test]
    fn le_cycle_se_pose_puis_se_defait() {
        let (mut app, soleil, camera) = app_de_test();
        app.update();
        // Coupé par défaut : rien n'est posé.
        assert!(app.world().get_resource::<HeureDuMonde>().is_none());
        assert!(app.world().get::<SoleilDuCycle>(soleil).is_none());

        app.world_mut().resource_mut::<PanneauHeure>().actif = true;
        app.update();
        let w = app.world_mut();
        assert_eq!(*w.resource::<HeureDuMonde>(), HeureDuMonde::default());
        assert!(w.get::<SoleilDuCycle>(soleil).is_some());
        assert!(w.get::<ExpositionDuCycle>(camera).is_some());
        assert!(w.get::<NuitLisibleDuCycle>(camera).is_some());
        assert!(w.get::<AmbientLight>(camera).is_some());
        assert_eq!(w.query::<&ExpositionDuCycle>().iter(w).count(), 1, "Plan exclu");
        assert_eq!(w.query::<&LuneDuCycle>().iter(w).count(), 1);
        assert_eq!(
            w.query::<(&LuneDuCycle, &CascadeShadowConfig)>().iter(w).count(),
            1
        );
        assert_eq!(w.query::<&EtoilesDuCycle>().iter(w).count(), 1);
        // Une seconde image ne double rien ; l'heure du panneau passe dans la ressource.
        w.resource_mut::<PanneauHeure>().heure.heure = 21.5;
        app.update();
        let w = app.world_mut();
        assert_eq!(w.resource::<HeureDuMonde>().heure, 21.5);
        assert_eq!(w.query::<&LuneDuCycle>().iter(w).count(), 1);
        assert_eq!(w.query::<&EtoilesDuCycle>().iter(w).count(), 1);

        // Le cycle (simulé) avait tourné le soleil et changé l'exposition : couper remet l'état fixe.
        w.get_mut::<Transform>(soleil).expect("Transform").rotation = Quat::from_rotation_x(1.0);
        w.get_mut::<DirectionalLight>(soleil)
            .expect("lumière")
            .shadow_maps_enabled = false;
        w.get_mut::<Exposure>(camera).expect("Exposure").ev100 = 4.0;
        w.resource_mut::<PanneauHeure>().actif = false;
        app.update();
        let w = app.world_mut();
        assert!(w.get_resource::<HeureDuMonde>().is_none());
        assert!(w.get::<SoleilDuCycle>(soleil).is_none());
        assert!(w.get::<ExpositionDuCycle>(camera).is_none());
        assert!(w.get::<NuitLisibleDuCycle>(camera).is_none());
        assert!(
            w.get::<AmbientLight>(camera).is_none(),
            "ambiance de la scène rendue"
        );
        assert_eq!(
            w.get::<Exposure>(camera).expect("Exposure").ev100,
            Exposure::SUNLIGHT.ev100
        );
        let l = *w.get::<DirectionalLight>(soleil).expect("lumière");
        assert!(l.shadow_maps_enabled && l.illuminance == 130_000.0);
        let attendue =
            super::super::soleil(super::super::HAUTEUR_SOLEIL_DEG, super::super::AZIMUT_SOLEIL_DEG);
        assert!(
            w.get::<Transform>(soleil)
                .expect("Transform")
                .rotation
                .abs_diff_eq(attendue, 1e-6)
        );
        assert_eq!(w.query::<&LuneDuCycle>().iter(w).count(), 0);
        assert_eq!(w.query::<&EtoilesDuCycle>().iter(w).count(), 0);
    }
}

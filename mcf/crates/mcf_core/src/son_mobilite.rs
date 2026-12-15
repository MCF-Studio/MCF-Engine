//! Synthèse continue des véhicules : moteur thermique, air et pneus d'une voiture ; eau, gréement et coque d'un
//! voilier. Une source stéréo, sans fichier sonore ni allocation sur le fil audio après initialisation.
//!
//! Voiture : le moteur (harmoniques d'allumage et grondement grave) ne dépend que du régime et de la charge. Les
//! autres bruits ont chacun leur loi de volume, nulle à l'arrêt : [`volume_air`] (vitesse seule, atténué dans
//! l'habitacle), [`volume_crissement`] (glissement sur sol dur), [`volume_gravier`] (roulement sur sol meuble).
//! Avant le 2026-12-05, un bruit d'air saturait dès 52 km/h : souffle constant en roulant (retour d'Aroun).
//! Le 2026-12-05 au soir (2e retour d'Aroun : « un son autre que le moteur, horrible, qui sature ») : le roulement
//! sur sol meuble était fait de grains brefs tirés au hasard (craquement de haut-parleur saturé, joué sur l'herbe,
//! donc presque partout hors route), le crissement était une note à modulation aléatoire forte, et le limiteur
//! final déformait le signal dès les faibles niveaux. Roulement continu, crissement plus rare et plus stable,
//! limiteur linéaire jusqu'à [`SEUIL_LIMITEUR`].
//! Le 2026-12-05 tard (3e retour d'Aroun : « quand j'accélère, le souffle fait un sifflement insoutenable ») : le
//! bruit du moteur, qui monte avec l'accélérateur, n'était filtré qu'au premier ordre (aigus au-dessus de 2 kHz
//! 4,6 fois plus forts pied au plancher qu'en ville) et le crissement, joué au départ quand les roues patinent, était
//! une note pure (sifflement). Bruit du moteur et bruit d'air filtrés au second ordre, crissement fait de bruit
//! filtré autour de sa note, sans note pure.
//! Le 2026-12-06 (4e retour d'Aroun : « le souffle est toujours là dès qu'on accélère ») : le grondement du moteur
//! était un bruit grave dont le volume suivait la charge (×3,8 pied au plancher). Le grondement est maintenant tonal
//! (demi-ordre d'allumage, irrégularité d'un cycle à quatre temps) ; il reste un fond de bruit très bas, fixe, qui ne
//! suit plus l'accélérateur ([`voix_moteur`]).
//!
//! Le 2026-12-15 (retour d'Aroun) : plus aucun bruit d'air en voiture (le synthétiseur ne joue plus
//! [`volume_air`], gardée pour un réglage futur) ; crissement seulement sur gros dérapage ou burn
//! ([`volume_crissement`] : seuils 1,1 → 1,6 fois le pic et 1 → 2,5 m/s de glissement).

use bevy::{
    audio::{AddAudioSource, ChannelCount, Decodable, SampleRate, Source},
    prelude::*,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

const FREQUENCE: u32 = 48_000;
const BLOC: usize = 480;

/// Paramètres lus par le fil audio une fois par bloc de 10 ms.
#[derive(Clone, Copy, Debug, Default)]
pub struct EntreesMobilite {
    /// 0 : silence, 1 : voiture, 2 : voilier.
    pub type_son: u32,
    /// Régime réel du moteur (tr/min).
    pub regime: f32,
    /// Charge moteur, de 0 à 1.
    pub charge: f32,
    /// Vitesse (m/s).
    pub vitesse: f32,
    /// Vent apparent (m/s).
    pub vent: f32,
    /// Faseyement des voiles, de 0 à 1.
    pub faseyement: f32,
    /// Part de toile réellement établie ; aucune toile qui bat lorsque tout est serré.
    pub voilure: f32,
    /// Mouvement de la coque (rad/s).
    pub roulis: f32,
    /// Intensité du dernier choc.
    pub choc: f32,
    /// Numéro du choc ; un choc n'est joué qu'une fois.
    pub numero_choc: u64,
    /// Gain final fixé par l'application.
    pub volume: f32,
    /// Écoute depuis l'habitacle, de 0 (caméra extérieure) à 1 (vue intérieure) : bruit d'air atténué.
    pub interieur: f32,
    /// Glissement normalisé des pneus au sol, le plus fort des roues (1 = pic d'adhérence).
    pub glissement: f32,
    /// Vitesse de glissement des pneus au sol, la plus forte des roues (m/s) : sans elle, un petit écart à très
    /// basse vitesse donnerait un fort glissement relatif (crissement en manœuvre).
    pub vitesse_glissement: f32,
    /// Part des roues sur un sol meuble (terre, gravier, sable, herbe, boue), de 0 à 1.
    pub sol_meuble: f32,
}

/// Vitesse sous laquelle la voiture ne fait aucun bruit d'air : 15 km/h (m/s).
pub const AIR_SEUIL_M_S: f32 = 15.0 / 3.6;
/// Vitesse du bruit d'air de référence, voie rapide : 130 km/h (m/s).
pub const AIR_PLEIN_M_S: f32 = 130.0 / 3.6;
/// Gain du bruit d'air à [`AIR_PLEIN_M_S`]. Niveau de l'ancien bruit d'air saturé (mesuré 0,012 efficace au
/// volume 0,5), mais atteint seulement sur voie rapide.
pub const AIR_MAX: f32 = 0.16;
/// Part du bruit d'air conservée dans l'habitacle.
pub const AIR_HABITACLE: f32 = 0.3;
/// Gain maximal du crissement des pneus.
pub const CRISSEMENT_MAX: f32 = 0.06;
/// Gain maximal du roulement sur sol meuble.
pub const GRAVIER_MAX: f32 = 0.1;
/// Niveau sous lequel le limiteur final ne change rien au signal.
pub const SEUIL_LIMITEUR: f32 = 0.5;

/// Limiteur final : linéaire jusqu'à [`SEUIL_LIMITEUR`], puis courbe douce (tangente hyperbolique) vers 1, de
/// pente continue. Une entrée non finie donne le silence.
pub fn limiter(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    let a = v.abs();
    if a <= SEUIL_LIMITEUR {
        return v;
    }
    let reste = 1.0 - SEUIL_LIMITEUR;
    (SEUIL_LIMITEUR + reste * ops::tanh((a - SEUIL_LIMITEUR) / reste)).copysign(v)
}

/// Pas de Hermite entre `a` et `b`, borné à [0, 1] ; 0 pour une entrée non finie.
fn lisse(a: f32, b: f32, x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Fond de bruit grave du moteur : fixe, il ne suit pas l'accélérateur (4e retour d'Aroun, 2026-12-06). Avant :
/// `1,4 × (0,18 + 0,5 × charge)`, soit 0,25 au ralenti et 0,95 pied au plancher.
const FOND_MOTEUR: f32 = 0.2;

/// Voix du moteur pour une phase d'allumage, une phase de demi-ordre (de 0 à 1), une charge (0 à 1) et un
/// échantillon de bruit grave filtré : harmoniques d'allumage et grondement tonal qui montent avec la charge, fond de
/// bruit fixe.
pub fn voix_moteur(phase: f32, phase_demi: f32, charge: f32, bruit_grave: f32) -> f32 {
    let a = phase * std::f32::consts::TAU;
    let allumage =
        (ops::sin(a) * 0.28 + ops::sin(a * 2.0) * 0.12 + ops::sin(a * 3.0) * 0.05) * (0.32 + charge * 0.68);
    let grondement = ops::sin(phase_demi * std::f32::consts::TAU) * 0.09 * (0.4 + charge * 0.6);
    allumage + grondement + bruit_grave * FOND_MOTEUR
}

/// Gain du bruit d'air : nul jusqu'à 15 km/h, puis croissant avec le carré de la vitesse au-delà (discret en ville,
/// présent sur voie rapide), plafonné à 1,5 fois [`AIR_MAX`] ; réduit à [`AIR_HABITACLE`] dans l'habitacle.
pub fn volume_air(vitesse: f32, interieur: f32) -> f32 {
    let v = borne(vitesse, 100.0);
    if v <= AIR_SEUIL_M_S {
        return 0.0;
    }
    let x = (v - AIR_SEUIL_M_S) / (AIR_PLEIN_M_S - AIR_SEUIL_M_S);
    let i = borne(interieur, 1.0);
    AIR_MAX * (x * x).min(1.5) * (1.0 - i * (1.0 - AIR_HABITACLE))
}

/// Gain du crissement : pneu nettement au-delà du pic d'adhérence qui glisse vraiment (plus de 2,5 m/s), sur sol
/// dur. Un virage ordinaire, au pic ou juste sous le pic, reste muet.
pub fn volume_crissement(glissement: f32, vitesse_glissement: f32, sol_meuble: f32) -> f32 {
    CRISSEMENT_MAX
        * lisse(1.6, 3.0, glissement)
        * lisse(2.5, 6.0, vitesse_glissement)
        * (1.0 - borne(sol_meuble, 1.0))
}

/// Gain du roulement sur sol meuble (gravillons, terre) : croît avec la vitesse jusqu'à 40 km/h et avec le
/// patinage ; nul sur sol dur et à l'arrêt. Le son est un bruit continu, sans impulsions.
pub fn volume_gravier(vitesse: f32, vitesse_glissement: f32, sol_meuble: f32) -> f32 {
    GRAVIER_MAX
        * borne(sol_meuble, 1.0)
        * (0.7 * lisse(0.3, 11.0, borne(vitesse, 100.0)) + 0.3 * lisse(0.5, 4.0, vitesse_glissement))
}

fn borne(v: f32, max: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, max) } else { 0.0 }
}

/// Synthétiseur réutilisable et testable sans périphérique sonore.
pub struct SynthMobilite {
    phase: f32,
    /// Phase du demi-ordre d'allumage (rotation du vilebrequin / 2 : un cycle complet à quatre temps).
    phase_demi: f32,
    phase_coque: f32,
    phase_toile: f32,
    phase_clapot: f32,
    toile: f32,
    air: f32,
    crisse: f32,
    gravier: f32,
    alea: u32,
    grave: f32,
    doux: f32,
    /// Second étage des filtres passe-bas : grondement du moteur et bruit d'air sans traîne d'aigus.
    grave2: f32,
    doux2: f32,
    /// Résonateur du crissement (deux derniers échantillons).
    crisse_1: f32,
    crisse_2: f32,
    gain: f32,
    moteur: f32,
    navire: f32,
    regime: f32,
    choc: f32,
    dernier_choc: u64,
}
impl Default for SynthMobilite {
    fn default() -> Self {
        Self {
            phase: 0.0,
            phase_demi: 0.0,
            phase_coque: 0.0,
            phase_toile: 0.0,
            phase_clapot: 0.0,
            toile: 0.0,
            air: 0.0,
            crisse: 0.0,
            gravier: 0.0,
            alea: 0x1678ab01,
            grave: 0.0,
            doux: 0.0,
            grave2: 0.0,
            doux2: 0.0,
            crisse_1: 0.0,
            crisse_2: 0.0,
            gain: 0.0,
            moteur: 0.0,
            navire: 0.0,
            regime: 800.0,
            choc: 0.0,
            dernier_choc: 0,
        }
    }
}
impl SynthMobilite {
    /// Remplit un tampon stéréo entrelacé (48 kHz), avec transitions de volume et de régime.
    pub fn rendre(&mut self, e: EntreesMobilite, sortie: &mut [f32]) {
        if e.numero_choc != self.dernier_choc {
            self.choc = borne(e.choc, 1.0);
            self.dernier_choc = e.numero_choc;
        }
        let gain = borne(e.volume, 1.0);
        let regime = borne(e.regime, 20_000.0);
        let vitesse = borne(e.vitesse, 100.0);
        let charge = borne(e.charge, 1.0);
        let vent = borne(e.vent, 50.0);
        let faseyement = borne(e.faseyement, 1.0) * borne(e.voilure, 1.0);
        let roulis = borne(e.roulis, 3.0);
        let voiture = e.type_son == 1;
        let (air, crisse, gravier) = if voiture {
            (
                // Pas de bruit d'air en voiture (retour d'Aroun 2026-12-15).
                0.0,
                volume_crissement(e.glissement, e.vitesse_glissement, e.sol_meuble),
                volume_gravier(vitesse, e.vitesse_glissement, e.sol_meuble),
            )
        } else {
            (0.0, 0.0, 0.0)
        };
        let glissement = borne(e.glissement, 4.0);
        // Résonateur du crissement : bande d'environ 230 Hz autour de 800 à 1 200 Hz (selon le glissement), gain
        // réglé pour une valeur efficace d'environ 0,5 par unité de volume (calcul de la puissance du bruit blanc
        // filtré). Coefficients calculés une fois par bloc.
        let (rc, gc) = (0.985_f32, 0.0275_f32);
        let wc = (800.0 + glissement * 100.0) * std::f32::consts::TAU / FREQUENCE as f32;
        let (c1, c2) = (2.0 * rc * ops::cos(wc), -rc * rc);
        for paire in sortie.as_chunks_mut::<2>().0 {
            self.gain += (gain - self.gain) * 0.001;
            self.moteur += ((e.type_son == 1) as u8 as f32 - self.moteur) * 0.001;
            self.navire += ((e.type_son == 2) as u8 as f32 - self.navire) * 0.001;
            self.toile += (faseyement - self.toile) * 0.001;
            self.regime += (regime - self.regime) * 0.0007;
            self.alea ^= self.alea << 13;
            self.alea ^= self.alea >> 17;
            self.alea ^= self.alea << 5;
            let bruit = self.alea as f32 / u32::MAX as f32 * 2.0 - 1.0;
            self.grave += (bruit - self.grave) * 0.018;
            self.doux += (bruit - self.doux) * 0.12;
            self.grave2 += (self.grave - self.grave2) * 0.018;
            self.doux2 += (self.doux - self.doux2) * 0.12;
            // Fréquence d'allumage d'un quatre cylindres quatre temps.
            self.phase = (self.phase + self.regime / 30.0 / FREQUENCE as f32).fract();
            self.phase_demi = (self.phase_demi + self.regime / 60.0 / FREQUENCE as f32).fract();
            self.phase_coque = (self.phase_coque + (95.0 + roulis * 65.0) / FREQUENCE as f32).fract();
            self.phase_toile = (self.phase_toile + (3.0 + vent * 0.15) / FREQUENCE as f32).fract();
            let moteur = voix_moteur(self.phase, self.phase_demi, charge, self.grave2);
            // Air, pneus : chacun sa loi de volume (voir l'en-tête), lissée pour éviter les clics.
            self.air += (air - self.air) * 0.001;
            self.crisse += (crisse - self.crisse) * 0.001;
            self.gravier += (gravier - self.gravier) * 0.001;
            // Air : bande moyenne (≈ 140 à 900 Hz), pentes du second ordre, sans aigus de souffle.
            let air = (self.doux2 - self.grave2) * 1.2 * self.air;
            // Crissement : bruit filtré autour de sa note (une note pure sifflait, retour d'Aroun 2026-12-05).
            let r = gc * bruit + c1 * self.crisse_1 + c2 * self.crisse_2;
            self.crisse_2 = self.crisse_1;
            self.crisse_1 = if r.is_finite() { r } else { 0.0 };
            let crisse = r * self.crisse;
            // Roulement sur sol meuble : bruit continu grave et moyen. Des grains brefs tirés au hasard sonnaient
            // comme un haut-parleur qui sature (retour d'Aroun, 2026-12-05).
            let gravier = (self.doux - self.grave * 0.5) * self.gravier;
            let moteur = moteur + air + crisse + gravier;
            // Clapot discontinu : des passages d'eau espacés, sans tapis de bruit de cascade.
            self.phase_clapot =
                (self.phase_clapot + (0.43 + vitesse.min(12.0) * 0.035) / FREQUENCE as f32).fract();
            let passage = (ops::sin(self.phase_clapot * std::f32::consts::TAU) - 0.25).max(0.0);
            let passage = passage * passage;
            // Pas de « gouttes » tonales : une sinusoïde qui glisse vers l'aigu sonnait comme une bulle qui
            // éclate (retour d'Aroun, 2026-12-05). L'eau reste un bruit filtré, sans note.
            let eau = (self.doux - self.grave) * passage * (0.1 + (vitesse / 45.0).min(0.25))
                + self.grave * (0.008 + (vent / 2000.0).min(0.02));
            let craquement = ops::sin(self.phase_coque * std::f32::consts::TAU)
                * self.grave.abs()
                * roulis.min(0.6)
                * 0.25
                * passage;
            let voile = self.doux
                * self.toile
                * (0.4 + ops::sin(self.phase_toile * std::f32::consts::TAU).abs())
                * (vent / 20.0).min(1.0)
                * 0.15;
            self.choc *= 0.99988;
            let bateau = (eau + craquement + voile + self.doux * self.choc * 0.7) * 0.45;
            let v = (moteur * self.moteur + bateau * self.navire) * self.gain;
            // Limiteur ; une entrée invalide ne doit jamais atteindre le périphérique.
            let v = limiter(v);
            paire[0] = v;
            paire[1] = v;
        }
    }
}

/// Contrôle de la source, écrit par le jeu ou l'éditeur.
#[derive(Resource, Clone, Default)]
pub struct SonMobilite(Arc<Mutex<EntreesMobilite>>);
impl SonMobilite {
    /// Transmet le dernier état, sans bloquer la simulation si le fil audio le lit.
    pub fn transmettre(&self, entrees: EntreesMobilite) {
        if let Ok(mut e) = self.0.try_lock() {
            *e = entrees;
        }
    }
}

/// Volume local, réglable de 0 à 1.
#[derive(Resource)]
pub struct VolumeMobilite(pub f32);
impl Default for VolumeMobilite {
    fn default() -> Self {
        Self(0.5)
    }
}

#[derive(Asset, TypePath, Clone)]
struct SourceMobilite(Arc<Mutex<EntreesMobilite>>);
struct DecodeurMobilite {
    partage: Arc<Mutex<EntreesMobilite>>,
    entrees: EntreesMobilite,
    synth: SynthMobilite,
    tampon: [f32; BLOC * 2],
    position: usize,
}
impl Iterator for DecodeurMobilite {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.position == self.tampon.len() {
            if let Ok(e) = self.partage.try_lock() {
                self.entrees = *e;
            }
            self.synth.rendre(self.entrees, &mut self.tampon);
            self.position = 0;
        }
        let v = self.tampon[self.position];
        self.position += 1;
        Some(v)
    }
}
impl Source for DecodeurMobilite {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::MIN.saturating_add(1)
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(FREQUENCE).unwrap_or(SampleRate::MIN)
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
impl Decodable for SourceMobilite {
    type Decoder = DecodeurMobilite;
    fn decoder(&self) -> Self::Decoder {
        DecodeurMobilite {
            partage: self.0.clone(),
            entrees: EntreesMobilite::default(),
            synth: SynthMobilite::default(),
            tampon: [0.0; BLOC * 2],
            position: BLOC * 2,
        }
    }
}

/// Une voix pour le véhicule actuellement piloté ; nécessite l'AudioPlugin de Bevy.
pub struct McfSonMobilitePlugin;
impl Plugin for McfSonMobilitePlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<SourceMobilite>()
            .init_resource::<SonMobilite>()
            .init_resource::<VolumeMobilite>()
            .add_systems(
                Startup,
                |mut c: Commands, son: Res<SonMobilite>, mut sources: ResMut<Assets<SourceMobilite>>| {
                    c.spawn((
                        Name::new("Son du véhicule piloté"),
                        AudioPlayer(sources.add(SourceMobilite(son.0.clone()))),
                    ));
                },
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Niveaux efficaces d'une voiture après 1 s de mise en route : (total, aigus au-dessus de ~2 kHz, part liée à
    /// la vitesse). La part liée à la vitesse est l'écart avec le même rendu à l'arrêt (même bruit, même graine).
    fn niveaux_voiture(e: EntreesMobilite) -> (f32, f32, f32) {
        let arret = EntreesMobilite { vitesse: 0.0, ..e };
        let (mut a, mut b) = (SynthMobilite::default(), SynthMobilite::default());
        let (mut ta, mut tb) = ([0.0; 960], [0.0; 960]);
        for _ in 0..50 {
            a.rendre(e, &mut ta);
            b.rendre(arret, &mut tb);
        }
        let (mut total, mut aigu, mut ecart) = (0.0_f64, 0.0_f64, 0.0_f64);
        let mut bas = [0.0_f32; 3];
        let n = 100;
        for _ in 0..n {
            a.rendre(e, &mut ta);
            b.rendre(arret, &mut tb);
            for (x, y) in ta.iter().step_by(2).zip(tb.iter().step_by(2)) {
                // Passe-haut d'ordre 3 à ~2 kHz (trois fois x − passe-bas(x)) : les harmoniques fortes du moteur
                // (200 à 600 Hz) ne fuient presque plus dans la mesure des aigus.
                let mut h = *x;
                for b in &mut bas {
                    *b += (h - *b) * 0.23;
                    h -= *b;
                }
                total += f64::from(x * x);
                aigu += f64::from(h * h);
                ecart += f64::from((x - y) * (x - y));
            }
        }
        let m = f64::from(n * 480);
        let rms = |s: f64| ops::sqrt((s / m) as f32);
        (rms(total), rms(aigu), rms(ecart))
    }

    /// Pied au plancher, avec ou sans patinage : presque rien au-dessus de 2 kHz (3e retour d'Aroun, 2026-12-05 :
    /// « le souffle fait un sifflement insoutenable »). Avant le correctif : 0,0022 et 0,0035 au volume 0,5.
    #[test]
    fn plein_gaz_sans_sifflement() {
        let base = EntreesMobilite {
            type_son: 1,
            volume: 0.5,
            regime: 5500.0,
            charge: 1.0,
            ..default()
        };
        for e in [
            EntreesMobilite {
                vitesse: 30.0 / 3.6,
                glissement: 1.8,
                vitesse_glissement: 3.0,
                ..base
            },
            EntreesMobilite {
                regime: 6000.0,
                vitesse: 100.0 / 3.6,
                ..base
            },
        ] {
            let (total, aigu, _) = niveaux_voiture(e);
            assert!(aigu < 0.0012, "aigus {aigu} pour un total {total}");
            assert!(aigu < total * 0.012, "aigus {aigu} pour un total {total}");
        }
    }

    /// Le bruit (souffle) du moteur ne suit pas l'accélérateur : seules les parties tonales montent avec la charge
    /// (4e retour d'Aroun, 2026-12-06).
    #[test]
    fn souffle_du_moteur_independant_de_l_accelerateur() {
        for (phase, demi, bruit) in [(0.1, 0.3, 0.5), (0.7, 0.05, -0.8), (0.33, 0.9, 0.2)] {
            let part_bruit =
                |charge: f32| voix_moteur(phase, demi, charge, bruit) - voix_moteur(phase, demi, charge, 0.0);
            assert!((part_bruit(0.0) - part_bruit(1.0)).abs() < 1e-6);
            assert!((part_bruit(1.0) - bruit * FOND_MOTEUR).abs() < 1e-6);
        }
    }

    /// Mesure brute, affichée par `cargo test -p mcf_core --lib mesure_ -- --nocapture`.
    #[test]
    fn mesure_niveaux_voiture() {
        let base = EntreesMobilite {
            type_son: 1,
            volume: 0.5,
            ..default()
        };
        for (nom, e) in [
            (
                "arrêt, ralenti",
                EntreesMobilite {
                    regime: 850.0,
                    ..base
                },
            ),
            (
                "50 km/h, 2 200 tr/min, gaz 0,2",
                EntreesMobilite {
                    regime: 2200.0,
                    charge: 0.2,
                    vitesse: 50.0 / 3.6,
                    ..base
                },
            ),
            (
                "130 km/h, 3 000 tr/min, gaz 0,4",
                EntreesMobilite {
                    regime: 3000.0,
                    charge: 0.4,
                    vitesse: 130.0 / 3.6,
                    ..base
                },
            ),
            (
                "départ pied au plancher, 5 500 tr/min, 30 km/h, roues qui patinent",
                EntreesMobilite {
                    regime: 5500.0,
                    charge: 1.0,
                    vitesse: 30.0 / 3.6,
                    glissement: 1.8,
                    vitesse_glissement: 3.0,
                    ..base
                },
            ),
            (
                "pied au plancher, 6 000 tr/min, 100 km/h, sans patinage",
                EntreesMobilite {
                    regime: 6000.0,
                    charge: 1.0,
                    vitesse: 100.0 / 3.6,
                    ..base
                },
            ),
            (
                "50 km/h sur la terre",
                EntreesMobilite {
                    regime: 2200.0,
                    charge: 0.2,
                    vitesse: 50.0 / 3.6,
                    sol_meuble: 1.0,
                    ..base
                },
            ),
        ] {
            let (total, aigu, vitesse) = niveaux_voiture(e);
            println!(
                "MESURE {nom} : total {total:.4}, aigus > 2 kHz {aigu:.4}, part liée à la vitesse {vitesse:.4}"
            );
        }
    }

    #[test]
    fn limiteur_lineaire_puis_doux() {
        for i in 0..=50 {
            let v = i as f32 * 0.01;
            assert_eq!(limiter(v), v, "aucune déformation sous le seuil");
            assert_eq!(limiter(-v), -v);
        }
        let mut avant = limiter(SEUIL_LIMITEUR);
        for i in 1..=2000 {
            let v = SEUIL_LIMITEUR + i as f32 * 0.005;
            let l = limiter(v);
            assert!(l >= avant && l <= 1.0, "{v} : {l}");
            // Pente continue au seuil : pas de cassure audible.
            assert!(l - avant <= 0.005 + 1e-6);
            avant = l;
        }
        assert_eq!(limiter(f32::NAN), 0.0);
        assert_eq!(limiter(f32::INFINITY), 0.0);
    }

    /// Roulement sur la terre : bruit continu, sans impulsions (facteur de crête de la part liée au sol).
    #[test]
    fn roulement_sans_craquements() {
        let e = EntreesMobilite {
            type_son: 1,
            regime: 2200.0,
            charge: 0.2,
            vitesse: 50.0 / 3.6,
            volume: 0.5,
            sol_meuble: 1.0,
            ..default()
        };
        let dur = EntreesMobilite { sol_meuble: 0.0, ..e };
        let (mut a, mut b) = (SynthMobilite::default(), SynthMobilite::default());
        let (mut ta, mut tb) = ([0.0; 960], [0.0; 960]);
        for _ in 0..50 {
            a.rendre(e, &mut ta);
            b.rendre(dur, &mut tb);
        }
        let (mut somme, mut crete) = (0.0_f64, 0.0_f32);
        for _ in 0..200 {
            a.rendre(e, &mut ta);
            b.rendre(dur, &mut tb);
            for (x, y) in ta.iter().zip(tb.iter()) {
                let d = x - y;
                somme += f64::from(d * d);
                crete = crete.max(d.abs());
            }
        }
        let efficace = ops::sqrt((somme / (200.0 * 960.0)) as f32);
        println!("MESURE roulement sur la terre : efficace {efficace:.4}, crête {crete:.4}");
        assert!(efficace > 0.002, "roulement inaudible : {efficace}");
        assert!(
            crete < 5.0 * efficace,
            "impulsions : crête {crete}, efficace {efficace}"
        );
    }

    #[test]
    fn loi_du_bruit_d_air() {
        let kmh = |v: f32| v / 3.6;
        assert_eq!(volume_air(0.0, 0.0), 0.0, "aucun souffle à l'arrêt");
        assert_eq!(volume_air(kmh(10.0), 0.0), 0.0);
        assert_eq!(volume_air(kmh(15.0), 0.0), 0.0);
        assert_eq!(volume_air(f32::NAN, 0.0), 0.0);
        let mut avant = 0.0;
        for k in 16..=250 {
            let g = volume_air(kmh(k as f32), 0.0);
            assert!(g >= avant && g <= 1.5 * AIR_MAX, "{k} km/h : {g}");
            avant = g;
        }
        let ville = volume_air(kmh(50.0), 0.0);
        let rapide = volume_air(kmh(130.0), 0.0);
        assert!((rapide - AIR_MAX).abs() < 1e-6);
        assert!(
            ville > 0.0 && ville < 0.15 * rapide,
            "ville {ville}, voie rapide {rapide}"
        );
        let dedans = volume_air(kmh(130.0), 1.0);
        assert!(
            (dedans - AIR_HABITACLE * rapide).abs() < 1e-6,
            "habitacle {dedans}"
        );
    }

    #[test]
    fn lois_des_pneus() {
        assert_eq!(volume_crissement(0.0, 0.0, 0.0), 0.0);
        assert_eq!(
            volume_gravier(0.0, 0.0, 1.0),
            0.0,
            "rien à l'arrêt, même sur la terre"
        );
        assert_eq!(volume_gravier(20.0, 0.0, 0.0), 0.0, "rien sur l'asphalte");
        assert_eq!(
            volume_crissement(0.5, 2.0, 0.0),
            0.0,
            "sous le pic : pas de crissement"
        );
        assert_eq!(
            volume_crissement(1.05, 2.0, 0.0),
            0.0,
            "virage au pic : pas de crissement"
        );
        assert_eq!(
            volume_crissement(3.0, 0.2, 0.0),
            0.0,
            "manœuvre lente : pas de crissement"
        );
        assert_eq!(volume_crissement(3.0, 5.0, 1.0), 0.0, "la terre ne crisse pas");
        assert!(
            (volume_crissement(3.0, 6.0, 0.0) - CRISSEMENT_MAX).abs() < 1e-6,
            "patinage franc"
        );
        assert!(volume_gravier(15.0, 0.0, 1.0) > volume_gravier(3.0, 0.0, 1.0));
        assert!(volume_gravier(15.0, 0.0, 1.0) <= GRAVIER_MAX);
        assert_eq!(volume_crissement(f32::NAN, f32::NAN, f32::NAN), 0.0);
        assert_eq!(volume_gravier(f32::NAN, f32::NAN, f32::NAN), 0.0);
    }

    #[test]
    fn voiture_arretee_moteur_seul() {
        // À l'arrêt, ni l'habitacle ni le sol ne changent le son : il ne reste que le moteur.
        let ralenti = EntreesMobilite {
            type_son: 1,
            regime: 850.0,
            volume: 0.5,
            ..default()
        };
        let (mut a, mut b) = (SynthMobilite::default(), SynthMobilite::default());
        let (mut ta, mut tb) = ([0.0; 960], [0.0; 960]);
        for _ in 0..100 {
            a.rendre(ralenti, &mut ta);
            b.rendre(
                EntreesMobilite {
                    interieur: 1.0,
                    sol_meuble: 1.0,
                    glissement: 0.3,
                    ..ralenti
                },
                &mut tb,
            );
            assert_eq!(ta, tb);
        }
        // Sans bruit d'air (2026-12-15), la vitesse n'ajoute rien sur sol dur, en ville comme sur voie rapide.
        let ville = niveaux_voiture(EntreesMobilite {
            vitesse: 50.0 / 3.6,
            ..ralenti
        })
        .2;
        let rapide = niveaux_voiture(EntreesMobilite {
            vitesse: 130.0 / 3.6,
            ..ralenti
        })
        .2;
        assert!(
            ville < 1e-4 && rapide < 1e-4,
            "ville {ville}, voie rapide {rapide}"
        );
    }

    #[test]
    fn bateau_discret_et_choc_distinct_du_fond() {
        let mut s = SynthMobilite::default();
        let mut b = [0.0; 960];
        let e = EntreesMobilite {
            type_son: 2,
            vent: 5.0,
            volume: 1.0,
            ..default()
        };
        let mut energie = 0.0_f64;
        for _ in 0..1000 {
            s.rendre(e, &mut b);
            energie += b.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>();
        }
        let fond = ops::sqrt((energie / (1000.0 * 960.0)) as f32);
        assert!(fond < 0.01, "fond continu trop fort : {fond}");
        let mut choc = 0.0;
        for _ in 0..10 {
            s.rendre(
                EntreesMobilite {
                    choc: 1.0,
                    numero_choc: 1,
                    ..e
                },
                &mut b,
            );
            choc += b.iter().map(|v| v * v).sum::<f32>();
        }
        let choc = ops::sqrt(choc / 9600.0);
        assert!(choc > fond * 2.0, "impact noyé dans le bruit : {choc} vs {fond}");
    }
    #[test]
    fn voiles_serrees_sans_faseyement_sonore() {
        let mut reference = SynthMobilite::default();
        let mut bateau = SynthMobilite::default();
        let mut a = [0.0; 960];
        let mut b = [0.0; 960];
        let e = EntreesMobilite {
            type_son: 2,
            volume: 0.5,
            vent: 15.0,
            ..default()
        };
        for _ in 0..50 {
            reference.rendre(e, &mut a);
            bateau.rendre(EntreesMobilite { faseyement: 1.0, ..e }, &mut b);
            assert_eq!(a, b, "toile serrée : le bruit de toile doit être nul");
        }
        for _ in 0..50 {
            reference.rendre(e, &mut a);
            bateau.rendre(
                EntreesMobilite {
                    faseyement: 1.0,
                    voilure: 1.0,
                    ..e
                },
                &mut b,
            );
        }
        assert!(
            a.iter().zip(b).any(|(a, b)| (a - b).abs() > 0.0002),
            "toile établie : le faseyement reste audible"
        );
        for _ in 0..50 {
            reference.rendre(e, &mut a);
            bateau.rendre(EntreesMobilite { faseyement: 1.0, ..e }, &mut b);
        }
        assert!(
            a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.0001),
            "le son doit s'éteindre après réduction de toile"
        );
    }

    #[test]
    fn silence_bornes_et_reprise_sans_clic() {
        let mut s = SynthMobilite::default();
        let mut b = [0.0; 960];
        s.rendre(EntreesMobilite::default(), &mut b);
        assert!(b.iter().all(|v| *v == 0.0));
        for type_son in [1, 2] {
            for _ in 0..100 {
                s.rendre(
                    EntreesMobilite {
                        type_son,
                        regime: 6000.0,
                        charge: 1.0,
                        vitesse: 20.0,
                        vent: 20.0,
                        faseyement: 1.0,
                        roulis: 0.5,
                        volume: 1.0,
                        ..default()
                    },
                    &mut b,
                );
            }
            assert!(b.iter().all(|v| v.is_finite() && v.abs() < 1.0));
            assert!(b.iter().any(|v| v.abs() > 0.0005));
            assert!(b.windows(2).all(|p| (p[1] - p[0]).abs() < 0.5));
        }
        for _ in 0..100 {
            s.rendre(
                EntreesMobilite {
                    regime: f32::NAN,
                    volume: f32::NAN,
                    ..default()
                },
                &mut b,
            );
        }
        assert!(b.iter().all(|v| v.is_finite() && v.abs() < 0.0001));
    }
}

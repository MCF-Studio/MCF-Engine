//! Synthèse continue des véhicules : moteur thermique ou eau, gréement et coque d'un voilier.
//! Une source stéréo, sans fichier sonore ni allocation sur le fil audio après initialisation.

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
}

fn borne(v: f32, max: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, max) } else { 0.0 }
}

/// Synthétiseur réutilisable et testable sans périphérique sonore.
pub struct SynthMobilite {
    phase: f32,
    phase_coque: f32,
    phase_toile: f32,
    phase_clapot: f32,
    phase_goutte: f32,
    goutte: f32,
    toile: f32,
    alea: u32,
    grave: f32,
    doux: f32,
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
            phase_coque: 0.0,
            phase_toile: 0.0,
            phase_clapot: 0.0,
            phase_goutte: 0.0,
            goutte: 0.0,
            toile: 0.0,
            alea: 0x1678ab01,
            grave: 0.0,
            doux: 0.0,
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
            // Fréquence d'allumage d'un quatre cylindres quatre temps.
            self.phase = (self.phase + self.regime / 30.0 / FREQUENCE as f32).fract();
            self.phase_coque = (self.phase_coque + (95.0 + roulis * 65.0) / FREQUENCE as f32).fract();
            self.phase_toile = (self.phase_toile + (3.0 + vent * 0.15) / FREQUENCE as f32).fract();
            let a = self.phase * std::f32::consts::TAU;
            let moteur = (ops::sin(a) * 0.28 + ops::sin(a * 2.0) * 0.12 + ops::sin(a * 3.0) * 0.05)
                * (0.32 + charge * 0.68)
                + self.grave * (0.18 + charge * 0.5)
                + self.doux * (vitesse / 80.0).min(0.18);
            // Clapot discontinu : des passages d'eau espacés, sans tapis de bruit de cascade.
            self.phase_clapot =
                (self.phase_clapot + (0.43 + vitesse.min(12.0) * 0.035) / FREQUENCE as f32).fract();
            let passage = (ops::sin(self.phase_clapot * std::f32::consts::TAU) - 0.25).max(0.0);
            let passage = passage * passage;
            if self.alea as f32 / (u32::MAX as f32) < (0.7 + vitesse.min(12.0) * 0.18) / FREQUENCE as f32 {
                self.goutte = 0.12 + (vitesse / 100.0).min(0.08);
                self.phase_goutte = 0.0;
            }
            self.goutte *= 0.9991;
            self.phase_goutte = (self.phase_goutte
                + (230.0 + 450.0 * (1.0 - self.goutte * 5.0).max(0.0)) / FREQUENCE as f32)
                .fract();
            let goutte = ops::sin(self.phase_goutte * std::f32::consts::TAU) * self.goutte;
            let eau = (self.doux - self.grave) * passage * (0.1 + (vitesse / 45.0).min(0.25))
                + self.grave * (0.008 + (vent / 2000.0).min(0.02))
                + goutte;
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
            // Limiteur doux ; une entrée invalide ne doit jamais atteindre le périphérique.
            let v = v / (1.0 + v.abs());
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

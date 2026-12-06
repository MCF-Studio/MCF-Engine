//! Hachage entier déterministe : aucune virgule flottante, aucun état caché, même résultat sur toute machine.

/// Incrément de SplitMix64 (partie fractionnaire du nombre d'or sur 64 bits).
const OR: u64 = 0x9E37_79B9_7F4A_7C15;

/// Finaliseur de SplitMix64 (Steele, Lea et Flood, 2014).
#[inline]
const fn finaliser(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Mélange une valeur de 64 bits. `melanger(0)` = premier tirage de SplitMix64 depuis l'état 0.
#[inline]
pub const fn melanger(x: u64) -> u64 {
    finaliser(x.wrapping_add(OR))
}

/// Combine un hachage et une valeur. L'ordre compte : `combiner(a, b) != combiner(b, a)` en général.
#[inline]
pub const fn combiner(h: u64, v: u64) -> u64 {
    melanger(h ^ melanger(v))
}

/// Convertit un hachage en nombre de [0, 1) : 24 bits de poids fort, conversion exacte en `f32`.
#[inline]
pub fn unite(h: u64) -> f32 {
    (h >> 40) as f32 / (1u32 << 24) as f32
}

/// Suite de tirages pseudo-aléatoires déterministe (SplitMix64).
#[derive(Debug, Clone)]
pub struct Alea {
    etat: u64,
}

impl Alea {
    /// Suite qui part de la graine donnée.
    pub const fn new(graine: u64) -> Self {
        Self { etat: graine }
    }

    /// Tirage suivant sur 64 bits.
    #[inline]
    pub fn suivant(&mut self) -> u64 {
        self.etat = self.etat.wrapping_add(OR);
        finaliser(self.etat)
    }

    /// Tirage suivant dans [0, 1).
    #[inline]
    pub fn unite(&mut self) -> f32 {
        unite(self.suivant())
    }
}

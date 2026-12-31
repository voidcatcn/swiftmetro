use serde::{Deserialize, Serialize};

/// Small deterministic PRNG used by every generated world.
/// SplitMix64 has no platform-specific behaviour and is stable across native and WASM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    pub fn next_f32(&mut self) -> f32 {
        const SCALE: f32 = 1.0 / ((1u64 << 24) as f32);
        ((self.next_u64() >> 40) as u32) as f32 * SCALE
    }

    pub fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }

    pub fn range_u32(&mut self, min: u32, max_exclusive: u32) -> u32 {
        if max_exclusive <= min {
            return min;
        }
        min + self.next_u32() % (max_exclusive - min)
    }

    pub fn chance(&mut self, probability: f32) -> bool {
        self.next_f32() < probability
    }
}

pub fn mix_u64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

pub fn hash_u32(x: u32, y: u32, seed: u64) -> u32 {
    let packed = ((x as u64) << 32) | y as u64;
    (mix_u64(packed ^ seed.wrapping_mul(0xD6E8_FEB8_6659_FD93)) >> 32) as u32
}

pub fn hash_unit(x: i32, y: i32, seed: u64) -> f32 {
    let ux = x as u32;
    let uy = y as u32;
    (hash_u32(ux, uy, seed) >> 8) as f32 / ((1u32 << 24) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_is_stable() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        let first: Vec<_> = (0..8).map(|_| a.next_u64()).collect();
        let second: Vec<_> = (0..8).map(|_| b.next_u64()).collect();
        assert_eq!(first, second);
        assert!(first.windows(2).all(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn unit_hash_is_bounded() {
        for x in -10..10 {
            for y in -10..10 {
                let value = hash_unit(x, y, 42);
                assert!((0.0..1.0).contains(&value));
            }
        }
    }
}

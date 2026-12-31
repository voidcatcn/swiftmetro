use crate::rng::hash_u32;

const DIAGONAL: f32 = std::f32::consts::FRAC_1_SQRT_2;

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn gradient(hash: u32, x: f32, y: f32) -> f32 {
    match hash & 7 {
        0 => x,
        1 => -x,
        2 => y,
        3 => -y,
        4 => (x + y) * DIAGONAL,
        5 => (-x + y) * DIAGONAL,
        6 => (x - y) * DIAGONAL,
        _ => (-x - y) * DIAGONAL,
    }
}

/// Deterministic gradient noise in the range approximately [-1, 1].
pub fn gradient_noise(seed: u64, x: f32, y: f32) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let u = fade(xf);
    let v = fade(yf);

    let aa = gradient(hash_u32(xi as u32, yi as u32, seed), xf, yf);
    let ba = gradient(hash_u32((xi + 1) as u32, yi as u32, seed), xf - 1.0, yf);
    let ab = gradient(hash_u32(xi as u32, (yi + 1) as u32, seed), xf, yf - 1.0);
    let bb = gradient(
        hash_u32((xi + 1) as u32, (yi + 1) as u32, seed),
        xf - 1.0,
        yf - 1.0,
    );

    lerp(lerp(aa, ba, u), lerp(ab, bb, u), v) * 1.4
}

/// Fractal Brownian motion in approximately [-1, 1].
pub fn fbm(seed: u64, x: f32, y: f32, octaves: u8, lacunarity: f32, gain: f32) -> f32 {
    let mut frequency = 1.0;
    let mut amplitude = 1.0;
    let mut total = 0.0;
    let mut normalizer = 0.0;
    for octave in 0..octaves {
        let octave_seed = seed.wrapping_add((octave as u64).wrapping_mul(0x9E37_79B9));
        total += gradient_noise(octave_seed, x * frequency, y * frequency) * amplitude;
        normalizer += amplitude;
        frequency *= lacunarity;
        amplitude *= gain;
    }
    if normalizer > 0.0 {
        (total / normalizer).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Ridged multifractal noise in [0, 1]. High values mark sharp uplifted ridges.
pub fn ridged_fbm(seed: u64, x: f32, y: f32, octaves: u8, lacunarity: f32, gain: f32) -> f32 {
    let mut frequency = 1.0;
    let mut amplitude = 1.0;
    let mut total = 0.0;
    let mut normalizer = 0.0;
    for octave in 0..octaves {
        let octave_seed = seed.wrapping_add((octave as u64 + 17).wrapping_mul(0x9E37_79B9));
        let n = gradient_noise(octave_seed, x * frequency, y * frequency);
        let ridge = 1.0 - n.abs();
        total += ridge * ridge * amplitude;
        normalizer += amplitude;
        frequency *= lacunarity;
        amplitude *= gain;
    }
    if normalizer > 0.0 {
        (total / normalizer).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_deterministic_and_bounded() {
        for y in 0..20 {
            for x in 0..20 {
                let a = gradient_noise(91, x as f32 * 0.37, y as f32 * 0.37);
                let b = gradient_noise(91, x as f32 * 0.37, y as f32 * 0.37);
                assert_eq!(a.to_bits(), b.to_bits());
                assert!((-1.25..=1.25).contains(&a));
            }
        }
    }

    #[test]
    fn fbm_normalises_output() {
        for i in 0..100 {
            let value = fbm(5, i as f32 * 0.13, i as f32 * 0.29, 5, 2.0, 0.5);
            assert!((-1.0..=1.0).contains(&value));
        }
    }
}

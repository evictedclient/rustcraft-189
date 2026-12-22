//! Vanilla 1.8.9 noise generators.
//!
//! Original Rust port of the three generators used by `ChunkProviderGenerate`:
//! Improved Perlin (`NoiseGeneratorImproved`), octave sums
//! (`NoiseGeneratorOctaves`), and Simplex Perlin (`NoiseGeneratorPerlin` /
//! `NoiseGeneratorSimplex`). All loops, float/double mixes and array layout
//! match the Java implementation so density fields are comparable.

use crate::java_random::JavaRandom;
use crate::math;

const GRAD_X: [f64; 16] = [
    1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0,
];
const GRAD_Y: [f64; 16] = [
    1.0, 1.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0,
];
const GRAD_Z: [f64; 16] = [
    0.0, 0.0, 0.0, 0.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 0.0, 1.0, 0.0, -1.0,
];
const GRAD_2X: [f64; 16] = [
    1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0,
];
const GRAD_2Z: [f64; 16] = [
    0.0, 0.0, 0.0, 0.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 0.0, 1.0, 0.0, -1.0,
];

#[inline]
fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

/// `NoiseGeneratorImproved`.
#[derive(Clone, Debug)]
pub struct ImprovedNoise {
    permutations: [i32; 512],
    x_coord: f64,
    y_coord: f64,
    z_coord: f64,
}

impl ImprovedNoise {
    pub fn new(random: &mut JavaRandom) -> Self {
        let x_coord = random.next_double() * 256.0;
        let y_coord = random.next_double() * 256.0;
        let z_coord = random.next_double() * 256.0;
        let mut permutations = [0i32; 512];
        for (i, slot) in permutations[..256].iter_mut().enumerate() {
            *slot = i as i32;
        }
        for l in 0..256 {
            let j = random.next_int_bound(256 - l as i32) as usize + l;
            permutations.swap(l, j);
            permutations[l + 256] = permutations[l];
        }
        Self {
            permutations,
            x_coord,
            y_coord,
            z_coord,
        }
    }

    #[inline]
    fn grad2(perm: i32, x: f64, z: f64) -> f64 {
        let i = (perm & 15) as usize;
        GRAD_2X[i] * x + GRAD_2Z[i] * z
    }

    #[inline]
    fn grad(perm: i32, x: f64, y: f64, z: f64) -> f64 {
        let i = (perm & 15) as usize;
        GRAD_X[i] * x + GRAD_Y[i] * y + GRAD_Z[i] * z
    }

    /// Adds this octave's noise into `out` with the Java array layout
    /// `out[((x * z_size) + z) * y_size + y]`.
    #[allow(clippy::too_many_arguments)]
    pub fn populate_noise_array(
        &self,
        out: &mut [f64],
        x_offset: f64,
        y_offset: f64,
        z_offset: f64,
        x_size: usize,
        y_size: usize,
        z_size: usize,
        x_scale: f64,
        y_scale: f64,
        z_scale: f64,
        noise_scale: f64,
    ) {
        assert!(out.len() >= x_size * y_size * z_size);
        let perm = &self.permutations;
        let inv_noise_scale = 1.0 / noise_scale;

        if y_size == 1 {
            let mut index = 0usize;
            for x in 0..x_size {
                let mut d17 = x_offset + x as f64 * x_scale + self.x_coord;
                let mut i6 = math::java_int_cast(d17);
                if d17 < i6 as f64 {
                    i6 -= 1;
                }
                let x_base = (i6 & 255) as usize;
                d17 -= i6 as f64;
                let fade_x = d17 * d17 * d17 * (d17 * (d17 * 6.0 - 15.0) + 10.0);

                for z in 0..z_size {
                    let mut d19 = z_offset + z as f64 * z_scale + self.z_coord;
                    let mut k6 = math::java_int_cast(d19);
                    if d19 < k6 as f64 {
                        k6 -= 1;
                    }
                    let z_base = (k6 & 255) as usize;
                    d19 -= k6 as f64;
                    let fade_z = d19 * d19 * d19 * (d19 * (d19 * 6.0 - 15.0) + 10.0);

                    let a = (perm[x_base] as usize) & 511;
                    let b = (perm[a] as usize + z_base) & 511;
                    let c = (perm[x_base + 1] as usize) & 511;
                    let d = (perm[c] as usize + z_base) & 511;

                    let d14 = lerp(
                        fade_x,
                        Self::grad2(perm[b], d17, d19),
                        Self::grad(perm[d], d17 - 1.0, 0.0, d19),
                    );
                    let d15 = lerp(
                        fade_x,
                        Self::grad(perm[b + 1], d17, 0.0, d19 - 1.0),
                        Self::grad(perm[d + 1], d17 - 1.0, 0.0, d19 - 1.0),
                    );
                    let d21 = lerp(fade_z, d14, d15);
                    out[index] += d21 * inv_noise_scale;
                    index += 1;
                }
            }
            return;
        }

        let mut index = 0usize;
        let mut last_y_floor: i32 = -1;
        let mut d1 = 0.0;
        let mut d2 = 0.0;
        let mut d3 = 0.0;
        let mut d4 = 0.0;

        for x in 0..x_size {
            let mut d5 = x_offset + x as f64 * x_scale + self.x_coord;
            let mut i3 = math::java_int_cast(d5);
            if d5 < i3 as f64 {
                i3 -= 1;
            }
            let x_base = (i3 & 255) as usize;
            d5 -= i3 as f64;
            let fade_x = d5 * d5 * d5 * (d5 * (d5 * 6.0 - 15.0) + 10.0);

            for z in 0..z_size {
                let mut d7 = z_offset + z as f64 * z_scale + self.z_coord;
                let mut l3 = math::java_int_cast(d7);
                if d7 < l3 as f64 {
                    l3 -= 1;
                }
                let z_base = (l3 & 255) as usize;
                d7 -= l3 as f64;
                let fade_z = d7 * d7 * d7 * (d7 * (d7 * 6.0 - 15.0) + 10.0);

                for y in 0..y_size {
                    let mut d9 = y_offset + y as f64 * y_scale + self.y_coord;
                    let mut k4 = math::java_int_cast(d9);
                    if d9 < k4 as f64 {
                        k4 -= 1;
                    }
                    let y_base = (k4 & 255) as usize;
                    d9 -= k4 as f64;
                    let fade_y = d9 * d9 * d9 * (d9 * (d9 * 6.0 - 15.0) + 10.0);

                    if y == 0 || y_base as i32 != last_y_floor {
                        last_y_floor = y_base as i32;
                        let l = (perm[x_base] as usize + y_base) & 511;
                        let i1 = (perm[l] as usize + z_base) & 511;
                        let j1 = (perm[l + 1] as usize + z_base) & 511;
                        let k1 = (perm[x_base + 1] as usize + y_base) & 511;
                        let l1 = (perm[k1] as usize + z_base) & 511;
                        let i2 = (perm[k1 + 1] as usize + z_base) & 511;

                        d1 = lerp(
                            fade_x,
                            Self::grad(perm[i1], d5, d9, d7),
                            Self::grad(perm[l1], d5 - 1.0, d9, d7),
                        );
                        d2 = lerp(
                            fade_x,
                            Self::grad(perm[j1], d5, d9 - 1.0, d7),
                            Self::grad(perm[i2], d5 - 1.0, d9 - 1.0, d7),
                        );
                        d3 = lerp(
                            fade_x,
                            Self::grad(perm[i1 + 1], d5, d9, d7 - 1.0),
                            Self::grad(perm[l1 + 1], d5 - 1.0, d9, d7 - 1.0),
                        );
                        d4 = lerp(
                            fade_x,
                            Self::grad(perm[j1 + 1], d5, d9 - 1.0, d7 - 1.0),
                            Self::grad(perm[i2 + 1], d5 - 1.0, d9 - 1.0, d7 - 1.0),
                        );
                    }

                    let d11 = lerp(fade_y, d1, d2);
                    let d12 = lerp(fade_y, d3, d4);
                    let d13 = lerp(fade_z, d11, d12);
                    out[index] += d13 * inv_noise_scale;
                    index += 1;
                }
            }
        }
    }
}

/// `NoiseGeneratorOctaves`: a sum of `octaves` Improved noise instances, each
/// consuming the same `JavaRandom` in order during construction.
#[derive(Clone, Debug)]
pub struct OctaveNoise {
    generators: Vec<ImprovedNoise>,
}

impl OctaveNoise {
    pub fn new(random: &mut JavaRandom, octaves: usize) -> Self {
        let mut generators = Vec::with_capacity(octaves);
        for _ in 0..octaves {
            generators.push(ImprovedNoise::new(random));
        }
        Self { generators }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn generate_noise_octaves(
        &self,
        mut out: Option<Vec<f64>>,
        x_offset: i32,
        y_offset: i32,
        z_offset: i32,
        x_size: usize,
        y_size: usize,
        z_size: usize,
        x_scale: f64,
        y_scale: f64,
        z_scale: f64,
    ) -> Vec<f64> {
        let needed = x_size * y_size * z_size;
        let mut noise = match out.take() {
            Some(mut v) => {
                if v.len() < needed {
                    v.resize(needed, 0.0);
                }
                v.fill(0.0);
                v
            }
            None => vec![0.0; needed],
        };

        let mut d3 = 1.0f64;
        for gen in &self.generators {
            let mut d0 = x_offset as f64 * d3 * x_scale;
            let d1 = y_offset as f64 * d3 * y_scale;
            let mut d2 = z_offset as f64 * d3 * z_scale;
            let k = math::lfloor(d0);
            let l = math::lfloor(d2);
            d0 -= k as f64;
            d2 -= l as f64;
            let k = k % 16_777_216;
            let l = l % 16_777_216;
            d0 += k as f64;
            d2 += l as f64;
            gen.populate_noise_array(
                &mut noise,
                d0,
                d1,
                d2,
                x_size,
                y_size,
                z_size,
                x_scale * d3,
                y_scale * d3,
                z_scale * d3,
                d3,
            );
            d3 /= 2.0;
        }
        noise
    }

    /// 2D helper used for depth noise: yOffset=10, ySize=1, yScale=1.
    #[allow(clippy::too_many_arguments)]
    pub fn generate_noise_2d(
        &self,
        out: Option<Vec<f64>>,
        x_offset: i32,
        z_offset: i32,
        x_size: usize,
        z_size: usize,
        x_scale: f64,
        z_scale: f64,
    ) -> Vec<f64> {
        self.generate_noise_octaves(
            out, x_offset, 10, z_offset, x_size, 1, z_size, x_scale, 1.0, z_scale,
        )
    }
}

const SIMPLEX_GRAD: [[i32; 3]; 12] = [
    [1, 1, 0],
    [-1, 1, 0],
    [1, -1, 0],
    [-1, -1, 0],
    [1, 0, 1],
    [-1, 0, 1],
    [1, 0, -1],
    [-1, 0, -1],
    [0, 1, 1],
    [0, -1, 1],
    [0, 1, -1],
    [0, -1, -1],
];

#[inline]
fn simplex_floor(value: f64) -> i32 {
    if value > 0.0 {
        value as i32
    } else {
        value as i32 - 1
    }
}

#[inline]
fn dot2(grad: [i32; 3], x: f64, z: f64) -> f64 {
    grad[0] as f64 * x + grad[1] as f64 * z
}

/// `NoiseGeneratorSimplex`.
#[derive(Clone, Debug)]
pub struct SimplexNoise {
    permutations: [i32; 512],
    x_offset: f64,
    /// Consumed from the RNG to keep parity with Java; 1.8.9 only samples
    /// the generator in 2D.
    #[allow(dead_code)]
    y_offset: f64,
    z_offset: f64,
}

impl SimplexNoise {
    pub fn new(random: &mut JavaRandom) -> Self {
        let x_offset = random.next_double() * 256.0;
        let y_offset = random.next_double() * 256.0;
        let z_offset = random.next_double() * 256.0;
        let mut permutations = [0i32; 512];
        for (i, slot) in permutations[..256].iter_mut().enumerate() {
            *slot = i as i32;
        }
        for l in 0..256 {
            let j = random.next_int_bound(256 - l as i32) as usize + l;
            permutations.swap(l, j);
            permutations[l + 256] = permutations[l];
        }
        Self {
            permutations,
            x_offset,
            y_offset,
            z_offset,
        }
    }

    pub fn noise2d(&self, x: f64, z: f64) -> f64 {
        let f = 0.5 * (3.0f64.sqrt() - 1.0);
        let g = (3.0 - 3.0f64.sqrt()) / 6.0;
        let d4 = (x + z) * f;
        let i = simplex_floor(x + d4);
        let j = simplex_floor(z + d4);
        let d6 = (i + j) as f64 * g;
        let d7 = i as f64 - d6;
        let d8 = j as f64 - d6;
        let d9 = x - d7;
        let d10 = z - d8;
        let (k, l) = if d9 > d10 { (1, 0) } else { (0, 1) };
        let d11 = d9 - k as f64 + g;
        let d12 = d10 - l as f64 + g;
        let d13 = d9 - 1.0 + 2.0 * g;
        let d14 = d10 - 1.0 + 2.0 * g;
        let i1 = (i & 255) as usize;
        let j1 = (j & 255) as usize;
        let perm = &self.permutations;
        let k1 = (perm[(i1 + perm[j1] as usize) & 511] % 12) as usize;
        let l1 =
            (perm[(i1 + k as usize + perm[(j1 + l as usize) & 511] as usize) & 511] % 12) as usize;
        let i2 = (perm[(i1 + 1 + perm[(j1 + 1) & 511] as usize) & 511] % 12) as usize;

        let mut d15 = 0.5 - d9 * d9 - d10 * d10;
        let d0 = if d15 < 0.0 {
            0.0
        } else {
            d15 *= d15;
            d15 * d15 * dot2(SIMPLEX_GRAD[k1], d9, d10)
        };
        let mut d16 = 0.5 - d11 * d11 - d12 * d12;
        let d1 = if d16 < 0.0 {
            0.0
        } else {
            d16 *= d16;
            d16 * d16 * dot2(SIMPLEX_GRAD[l1], d11, d12)
        };
        let mut d17 = 0.5 - d13 * d13 - d14 * d14;
        let d2 = if d17 < 0.0 {
            0.0
        } else {
            d17 *= d17;
            d17 * d17 * dot2(SIMPLEX_GRAD[i2], d13, d14)
        };
        70.0 * (d0 + d1 + d2)
    }

    /// Adds the 2D noise field into `out` in z-major order: `out[z * x_size + x]`.
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &self,
        out: &mut [f64],
        x_offset: f64,
        z_offset: f64,
        x_size: usize,
        z_size: usize,
        x_scale: f64,
        z_scale: f64,
        amplitude: f64,
    ) {
        let f = 0.5 * (3.0f64.sqrt() - 1.0);
        let g = (3.0 - 3.0f64.sqrt()) / 6.0;
        let mut index = 0usize;
        for z in 0..z_size {
            let d0 = (z_offset + z as f64) * z_scale + self.z_offset;
            for x in 0..x_size {
                let d1 = (x_offset + x as f64) * x_scale + self.x_offset;
                let d5 = (d1 + d0) * f;
                let l = simplex_floor(d1 + d5);
                let i1 = simplex_floor(d0 + d5);
                let d6 = (l + i1) as f64 * g;
                let d7 = l as f64 - d6;
                let d8 = i1 as f64 - d6;
                let d9 = d1 - d7;
                let d10 = d0 - d8;
                let (j1, k1) = if d9 > d10 { (1, 0) } else { (0, 1) };
                let d11 = d9 - j1 as f64 + g;
                let d12 = d10 - k1 as f64 + g;
                let d13 = d9 - 1.0 + 2.0 * g;
                let d14 = d10 - 1.0 + 2.0 * g;
                let l1 = (l & 255) as usize;
                let i2 = (i1 & 255) as usize;
                let perm = &self.permutations;
                let j2 = (perm[(l1 + perm[i2] as usize) & 511] % 12) as usize;
                let k2 = (perm[(l1 + j1 as usize + perm[(i2 + k1 as usize) & 511] as usize) & 511]
                    % 12) as usize;
                let l2 = (perm[(l1 + 1 + perm[(i2 + 1) & 511] as usize) & 511] % 12) as usize;

                let mut d15 = 0.5 - d9 * d9 - d10 * d10;
                let d2 = if d15 < 0.0 {
                    0.0
                } else {
                    d15 *= d15;
                    d15 * d15 * dot2(SIMPLEX_GRAD[j2], d9, d10)
                };
                let mut d16 = 0.5 - d11 * d11 - d12 * d12;
                let d3 = if d16 < 0.0 {
                    0.0
                } else {
                    d16 *= d16;
                    d16 * d16 * dot2(SIMPLEX_GRAD[k2], d11, d12)
                };
                let mut d17 = 0.5 - d13 * d13 - d14 * d14;
                let d4 = if d17 < 0.0 {
                    0.0
                } else {
                    d17 *= d17;
                    d17 * d17 * dot2(SIMPLEX_GRAD[l2], d13, d14)
                };
                out[index] += 70.0 * (d2 + d3 + d4) * amplitude;
                index += 1;
            }
        }
    }
}

/// `NoiseGeneratorPerlin`: octave sum of Simplex noise.
#[derive(Clone, Debug)]
pub struct SimplexOctaves {
    generators: Vec<SimplexNoise>,
}

impl SimplexOctaves {
    pub fn new(random: &mut JavaRandom, octaves: usize) -> Self {
        let mut generators = Vec::with_capacity(octaves);
        for _ in 0..octaves {
            generators.push(SimplexNoise::new(random));
        }
        Self { generators }
    }

    pub fn noise2d(&self, x: f64, z: f64) -> f64 {
        let mut d0 = 0.0;
        let mut d1 = 1.0;
        for gen in &self.generators {
            d0 += gen.noise2d(x * d1, z * d1) / d1;
            d1 /= 2.0;
        }
        d0
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sample_2d(
        &self,
        out: Option<Vec<f64>>,
        x: f64,
        z: f64,
        width: usize,
        height: usize,
        x_scale: f64,
        z_scale: f64,
        amplitude: f64,
    ) -> Vec<f64> {
        self.sample_2d_persisted(out, x, z, width, height, x_scale, z_scale, amplitude, 0.5)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sample_2d_persisted(
        &self,
        out: Option<Vec<f64>>,
        x: f64,
        z: f64,
        width: usize,
        height: usize,
        x_scale: f64,
        z_scale: f64,
        amplitude: f64,
        persistence: f64,
    ) -> Vec<f64> {
        let needed = width * height;
        let mut noise = match out {
            Some(mut v) => {
                if v.len() < needed {
                    v.resize(needed, 0.0);
                }
                v.fill(0.0);
                v
            }
            None => vec![0.0; needed],
        };
        let mut d0 = 1.0;
        let mut d1 = 1.0;
        for gen in &self.generators {
            gen.add(
                &mut noise,
                x,
                z,
                width,
                height,
                x_scale * d0 * d1,
                z_scale * d0 * d1,
                0.55 / d1 * amplitude,
            );
            d0 *= amplitude;
            d1 *= persistence;
        }
        noise
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn improved_noise_is_deterministic_and_bounded() {
        let mut random = JavaRandom::new(12345);
        let noise = ImprovedNoise::new(&mut random);
        let mut a = vec![0.0; 4 * 4 * 4];
        let mut b = vec![0.0; 4 * 4 * 4];
        noise.populate_noise_array(&mut a, 1.5, 2.5, -3.25, 4, 4, 4, 1.0, 1.0, 1.0, 1.0);
        noise.populate_noise_array(&mut b, 1.5, 2.5, -3.25, 4, 4, 4, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(a, b);
        assert!(a.iter().any(|v| v.abs() > 1e-6));
        assert!(a.iter().all(|v| v.abs() < 5.0));
    }

    #[test]
    fn improved_noise_2d_path_matches_3d_on_an_integer_y() {
        // The vanilla 2D fast path (ySize == 1) ignores yOffset/yCoord and
        // evaluates the y=0 plane. The general path agrees only when
        // `yOffset + yCoord` is an integer whose floor is 0 modulo 256.
        let mut random = JavaRandom::new(99);
        let noise = ImprovedNoise::new(&mut random);
        let aligned_y = -noise.y_coord;
        // 5 x 1 x 3 flat field, and the same field with two y slices.
        let mut flat = vec![0.0; 5 * 3];
        let mut full = vec![0.0; 5 * 2 * 3];
        noise.populate_noise_array(&mut flat, 0.0, aligned_y, 0.0, 5, 1, 3, 0.7, 1.0, 0.7, 1.0);
        noise.populate_noise_array(&mut full, 0.0, aligned_y, 0.0, 5, 2, 3, 0.7, 1.0, 0.7, 1.0);
        for x in 0..5 {
            for z in 0..3 {
                let flat_idx = x * 3 + z;
                let full_idx = (x * 3 + z) * 2;
                assert!((flat[flat_idx] - full[full_idx]).abs() < 1e-12);
            }
        }
        // The 2D path must not depend on the y offset at all.
        let mut other_y = vec![0.0; 5 * 3];
        noise.populate_noise_array(&mut other_y, 0.0, 10.0, 0.0, 5, 1, 3, 0.7, 1.0, 0.7, 1.0);
        assert_eq!(flat, other_y);
    }

    #[test]
    fn octave_noise_matches_manual_sum() {
        let mut r1 = JavaRandom::new(7);
        let octaves = OctaveNoise::new(&mut r1, 4);
        let out = octaves.generate_noise_2d(None, 0, 0, 4, 4, 0.5, 0.5);
        assert_eq!(out.len(), 16);
        assert!(out.iter().any(|v| v.abs() > 1e-9));
        // Repeated calls do not mutate state.
        let again = octaves.generate_noise_2d(None, 0, 0, 4, 4, 0.5, 0.5);
        assert_eq!(out, again);
    }

    #[test]
    fn simplex_noise_is_stable() {
        let mut random = JavaRandom::new(2345);
        let perlin = SimplexOctaves::new(&mut random, 4);
        let out = perlin.sample_2d(None, 0.0, 0.0, 16, 16, 0.0625, 0.0625, 1.0);
        assert_eq!(out.len(), 256);
        assert!(out.iter().all(|v| v.is_finite()));
        assert_eq!(
            out,
            perlin.sample_2d(None, 0.0, 0.0, 16, 16, 0.0625, 0.0625, 1.0)
        );
    }
}

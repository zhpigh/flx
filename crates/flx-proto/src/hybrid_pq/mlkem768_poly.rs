//! Pure-Rust FIPS 203 ML-KEM-768 ring arithmetic over `Z_3329[X]/(X^256 + 1)`.
//!
//! Implements NTT, InvNTT, MultiplyNTTs, ByteEncode/ByteDecode, Compress/Decompress,
//! SampleNTT, and SamplePolyCBD (`eta = 2`) with zero unsafe code.

use zeroize::Zeroize;

use super::keccak::{shake128_xof, shake256_parts};

pub const MLKEM_N: usize = 256;
pub const MLKEM_Q: u16 = 3329;
pub const MLKEM_K: usize = 3;
pub const MLKEM_ETA: usize = 2;
pub const MLKEM_DU: u32 = 10;
pub const MLKEM_DV: u32 = 4;

const INV_128_MOD_Q: u32 = 3303;
/// Constant-time Barrett multiplier: `floor(2^32 / 3329)` for exact mod-3329 reduction of `x < 3329^2`.
const BARRETT_M_32: u64 = 1_290_167;
/// Constant-time exact division multiplier: `ceil(2^36 / 3329)` for KyberSlash-free `compress_d`.
const COMPRESS_M_36: u64 = 20_642_679;

const fn bitrev7(mut x: usize) -> usize {
    let mut r = 0usize;
    let mut i = 0;
    while i < 7 {
        r = (r << 1) | (x & 1);
        x >>= 1;
        i += 1;
    }
    r
}

const fn pow_mod_q(mut base: u32, mut exp: usize) -> u16 {
    let mut acc = 1u32;
    let q = MLKEM_Q as u32;
    while exp > 0 {
        if (exp & 1) == 1 {
            acc = (acc * base) % q;
        }
        base = (base * base) % q;
        exp >>= 1;
    }
    acc as u16
}

const fn build_zetas() -> [u16; 128] {
    let mut out = [0u16; 128];
    let mut i = 0;
    while i < 128 {
        out[i] = pow_mod_q(17, bitrev7(i));
        i += 1;
    }
    out
}

const fn build_gammas() -> [u16; 128] {
    let mut out = [0u16; 128];
    let mut i = 0;
    while i < 128 {
        out[i] = pow_mod_q(17, 2 * bitrev7(i) + 1);
        i += 1;
    }
    out
}

const ZETAS: [u16; 128] = build_zetas();
const GAMMAS: [u16; 128] = build_gammas();

/// Polynomial in `Z_q[X]/(X^256 + 1)` with coefficients in `0..3329`.
#[derive(Clone)]
pub struct Poly {
    pub c: [u16; MLKEM_N],
}

impl Default for Poly {
    fn default() -> Self {
        Self { c: [0u16; MLKEM_N] }
    }
}

impl Drop for Poly {
    fn drop(&mut self) {
        self.c.zeroize();
    }
}

#[inline]
fn cond_sub_q(x: u32) -> u16 {
    let diff = x.wrapping_sub(MLKEM_Q as u32);
    let mask = ((diff as i32) >> 31) as u32;
    (diff.wrapping_add(mask & (MLKEM_Q as u32))) as u16
}

#[inline]
fn add_q(a: u16, b: u16) -> u16 {
    cond_sub_q((a as u32) + (b as u32))
}

#[inline]
fn sub_q(a: u16, b: u16) -> u16 {
    let diff = (a as u32).wrapping_sub(b as u32);
    let mask = ((diff as i32) >> 31) as u32;
    (diff.wrapping_add(mask & (MLKEM_Q as u32))) as u16
}

/// Branchless constant-time Barrett reduction modulo `3329` for `0 <= x < 3329^2` (zero `/` or `%`).
#[inline]
pub fn reduce_q_u32(x: u32) -> u16 {
    let q_hat = ((x as u64) * BARRETT_M_32) >> 32;
    let r = x - (q_hat as u32) * (MLKEM_Q as u32);
    cond_sub_q(r)
}

#[inline]
fn mul_q(a: u16, b: u16) -> u16 {
    reduce_q_u32((a as u32) * (b as u32))
}

impl Poly {
    pub fn add(&self, other: &Self) -> Self {
        let mut out = Self::default();
        for (i, slot) in out.c.iter_mut().enumerate() {
            *slot = add_q(self.c[i], other.c[i]);
        }
        out
    }

    pub fn sub(&self, other: &Self) -> Self {
        let mut out = Self::default();
        for (i, slot) in out.c.iter_mut().enumerate() {
            *slot = sub_q(self.c[i], other.c[i]);
        }
        out
    }

    /// FIPS 203 Algorithm 9: Number-Theoretic Transform (in-place).
    pub fn ntt(&mut self) {
        let mut i = 1usize;
        let mut len = 128usize;
        while len >= 2 {
            let mut start = 0usize;
            while start < MLKEM_N {
                let zeta = ZETAS[i];
                i += 1;
                for j in start..(start + len) {
                    let t = mul_q(zeta, self.c[j + len]);
                    self.c[j + len] = sub_q(self.c[j], t);
                    self.c[j] = add_q(self.c[j], t);
                }
                start += 2 * len;
            }
            len >>= 1;
        }
    }

    /// FIPS 203 Algorithm 10: Inverse Number-Theoretic Transform (in-place).
    pub fn inv_ntt(&mut self) {
        let mut i = 127usize;
        let mut len = 2usize;
        while len <= 128 {
            let mut start = 0usize;
            while start < MLKEM_N {
                let zeta = ZETAS[i];
                i = i.saturating_sub(1);
                for j in start..(start + len) {
                    let t = self.c[j];
                    self.c[j] = add_q(t, self.c[j + len]);
                    self.c[j + len] = mul_q(zeta, sub_q(self.c[j + len], t));
                }
                start += 2 * len;
            }
            len *= 2;
        }
        for coeff in &mut self.c {
            *coeff = reduce_q_u32((*coeff as u32) * INV_128_MOD_Q);
        }
    }

    /// FIPS 203 Algorithm 11 & 12: Multiplication of two NTT-domain polynomials.
    pub fn mul_ntt(&self, other: &Self) -> Self {
        let mut out = Self::default();
        for (i, &gamma) in GAMMAS.iter().enumerate() {
            let a0 = self.c[2 * i];
            let a1 = self.c[2 * i + 1];
            let b0 = other.c[2 * i];
            let b1 = other.c[2 * i + 1];
            out.c[2 * i] = add_q(mul_q(a0, b0), mul_q(mul_q(a1, b1), gamma));
            out.c[2 * i + 1] = add_q(mul_q(a0, b1), mul_q(a1, b0));
        }
        out
    }
}

/// FIPS 203 Algorithm 7: SampleNTT from `SHAKE128(rho || j || i)`.
pub fn sample_ntt(rho: &[u8; 32], col_j: u8, row_i: u8) -> Poly {
    let mut xof = shake128_xof(&[rho, &[col_j, row_i]]);
    let mut poly = Poly::default();
    let mut idx = 0usize;
    let mut buf = [0u8; 3];
    while idx < MLKEM_N {
        xof.squeeze(&mut buf);
        let d1 = (buf[0] as u16) | (((buf[1] & 0x0F) as u16) << 8);
        let d2 = ((buf[1] >> 4) as u16) | ((buf[2] as u16) << 4);
        if d1 < MLKEM_Q {
            poly.c[idx] = d1;
            idx += 1;
        }
        if d2 < MLKEM_Q && idx < MLKEM_N {
            poly.c[idx] = d2;
            idx += 1;
        }
    }
    poly
}

/// FIPS 203 Algorithm 8: SamplePolyCBD with `eta = 2` using `SHAKE256(sigma || n)`.
pub fn sample_cbd2(sigma: &[u8; 32], nonce: u8) -> Poly {
    let mut buf = [0u8; 64 * MLKEM_ETA];
    shake256_parts(&[sigma, &[nonce]], &mut buf);
    let mut poly = Poly::default();
    for (i, slot) in poly.c.iter_mut().enumerate() {
        let byte = buf[i >> 1];
        let nibble = if (i & 1) == 0 { byte & 0x0F } else { byte >> 4 };
        let a = (nibble & 1) + ((nibble >> 1) & 1);
        let b = ((nibble >> 2) & 1) + ((nibble >> 3) & 1);
        *slot = sub_q(a as u16, b as u16);
    }
    buf.zeroize();
    poly
}

/// Branchless, division-free constant-time `Compress_d(x)` (immune to KyberSlash1/2 timing attacks).
#[inline]
pub fn compress_d(x: u16, d: u32) -> u16 {
    let q_half = (MLKEM_Q as u64) >> 1;
    let num = ((x as u64) << d) + q_half;
    let mask = (1u64 << d) - 1;
    (((num * COMPRESS_M_36) >> 36) & mask) as u16
}

#[inline]
pub fn decompress_d(y: u16, d: u32) -> u16 {
    let q = MLKEM_Q as u64;
    let num = (y as u64) * q + (1u64 << (d - 1));
    (num >> d) as u16
}

/// FIPS 203 Algorithm 5: `ByteEncode_d` (for `d in {1, 4, 10, 12}`), branchless on secret bits.
pub fn byte_encode(coeffs: &[u16; MLKEM_N], d: u32) -> Vec<u8> {
    let total_bytes = (MLKEM_N * d as usize) >> 3;
    let mut out = vec![0u8; total_bytes];
    let mut bit_pos = 0usize;
    for &c in coeffs {
        for b in 0..(d as usize) {
            let bit = ((c >> b) & 1) as u8;
            out[bit_pos >> 3] |= bit << (bit_pos & 7);
            bit_pos += 1;
        }
    }
    out
}

/// FIPS 203 Algorithm 6: `ByteDecode_d` (for `d in {1, 4, 10, 12}`), division-free mod-q reduction.
pub fn byte_decode(bytes: &[u8], d: u32) -> Option<[u16; MLKEM_N]> {
    let expected = (MLKEM_N * d as usize) >> 3;
    if bytes.len() != expected {
        return None;
    }
    let mut coeffs = [0u16; MLKEM_N];
    let mut bit_pos = 0usize;
    for slot in &mut coeffs {
        let mut val = 0u16;
        for b in 0..(d as usize) {
            let bit = (bytes[bit_pos >> 3] >> (bit_pos & 7)) & 1;
            val |= (bit as u16) << b;
            bit_pos += 1;
        }
        *slot = if d == 12 { cond_sub_q(val as u32) } else { val };
    }
    Some(coeffs)
}

/// Strict FIPS 203 encapsulation-key modulus check (`all 12-bit coeffs < 3329`).
pub fn decode_ek_poly_strict(bytes: &[u8]) -> Option<Poly> {
    if bytes.len() != 384 {
        return None;
    }
    let mut poly = Poly::default();
    let mut bit_pos = 0usize;
    for slot in &mut poly.c {
        let mut val = 0u16;
        for b in 0..12 {
            let bit = (bytes[bit_pos >> 3] >> (bit_pos & 7)) & 1;
            val |= (bit as u16) << b;
            bit_pos += 1;
        }
        if val >= MLKEM_Q {
            return None;
        }
        *slot = val;
    }
    Some(poly)
}

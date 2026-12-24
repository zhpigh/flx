//! Pure-Rust FIPS 203 ML-KEM-768 KEM (`ek=1184B`, `dk=2400B`, `ct=1088B`, `ss=32B`)
//! with pluggable `MlKem768Provider` trait, Fujisaki-Okamoto implicit rejection, and `Zeroize`.

use std::fmt;

use constant_time_eq::constant_time_eq;
use zeroize::Zeroize;

use super::keccak::{sha3_256, sha3_512_parts, shake256_parts};
use super::mlkem768_poly::{
    MLKEM_DU, MLKEM_DV, MLKEM_K, MLKEM_N, Poly, byte_decode, byte_encode, compress_d,
    decode_ek_poly_strict, decompress_d, sample_cbd2, sample_ntt,
};

/// FIPS 203 ML-KEM-768 wire lengths.
pub const MLKEM768_EK_LEN: usize = 1184;
pub const MLKEM768_DK_LEN: usize = 2400;
pub const MLKEM768_CT_LEN: usize = 1088;
pub const MLKEM768_SS_LEN: usize = 32;

/// ML-KEM-768 public encapsulation key (1184 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MlKem768EncapKey(pub Vec<u8>);

/// Zeroize-on-drop ML-KEM-768 private decapsulation key (2400 bytes).
#[derive(Clone)]
pub struct MlKem768DecapKey(Vec<u8>);

impl MlKem768DecapKey {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn scrub(&mut self) -> bool {
        self.0.zeroize();
        self.0.iter().all(|&b| b == 0)
    }
}

impl fmt::Debug for MlKem768DecapKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MlKem768DecapKey([REDACTED])")
    }
}

impl Drop for MlKem768DecapKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// ML-KEM-768 ciphertext (1088 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MlKem768Ciphertext(pub Vec<u8>);

/// Zeroize-on-drop 32-byte shared secret.
#[derive(Clone)]
pub struct MlKem768SharedSecret(pub [u8; MLKEM768_SS_LEN]);

impl MlKem768SharedSecret {
    pub fn as_bytes(&self) -> &[u8; MLKEM768_SS_LEN] {
        &self.0
    }

    pub fn scrub(&mut self) -> bool {
        self.0.zeroize();
        self.0.iter().all(|&b| b == 0)
    }
}

impl fmt::Debug for MlKem768SharedSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MlKem768SharedSecret([REDACTED])")
    }
}

impl Drop for MlKem768SharedSecret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Pluggable ML-KEM-768 KEM provider interface (pure-Rust default or hardware/FIPS provider).
pub trait MlKem768Provider: Send + Sync {
    fn keygen_deterministic(
        &self,
        d: &[u8; 32],
        z: &[u8; 32],
    ) -> (MlKem768EncapKey, MlKem768DecapKey);

    fn encapsulate_deterministic(
        &self,
        ek: &MlKem768EncapKey,
        m: &[u8; 32],
    ) -> Result<(MlKem768Ciphertext, MlKem768SharedSecret), &'static str>;

    fn decapsulate(
        &self,
        dk: &MlKem768DecapKey,
        ct: &MlKem768Ciphertext,
    ) -> Result<MlKem768SharedSecret, &'static str>;

    fn keygen(&self) -> Result<(MlKem768EncapKey, MlKem768DecapKey), &'static str> {
        let mut d = [0u8; 32];
        let mut z = [0u8; 32];
        getrandom::fill(&mut d).map_err(|_| "csprng failure")?;
        getrandom::fill(&mut z).map_err(|_| "csprng failure")?;
        let pair = self.keygen_deterministic(&d, &z);
        d.zeroize();
        z.zeroize();
        Ok(pair)
    }

    fn encapsulate(
        &self,
        ek: &MlKem768EncapKey,
    ) -> Result<(MlKem768Ciphertext, MlKem768SharedSecret), &'static str> {
        let mut m = [0u8; 32];
        getrandom::fill(&mut m).map_err(|_| "csprng failure")?;
        let res = self.encapsulate_deterministic(ek, &m);
        m.zeroize();
        res
    }
}

/// Self-contained Apache-2.0 pure-Rust FIPS 203 ML-KEM-768 implementation.
#[derive(Debug, Default, Clone, Copy)]
pub struct PureRustMlKem768;

impl MlKem768Provider for PureRustMlKem768 {
    fn keygen_deterministic(
        &self,
        d: &[u8; 32],
        z: &[u8; 32],
    ) -> (MlKem768EncapKey, MlKem768DecapKey) {
        let (ek_pke, mut dk_pke) = kpke_keygen(d);
        let h_ek = sha3_256(&ek_pke);
        let mut dk = Vec::with_capacity(MLKEM768_DK_LEN);
        dk.extend_from_slice(&dk_pke);
        dk.extend_from_slice(&ek_pke);
        dk.extend_from_slice(&h_ek);
        dk.extend_from_slice(z);
        dk_pke.zeroize();
        (MlKem768EncapKey(ek_pke), MlKem768DecapKey(dk))
    }

    fn encapsulate_deterministic(
        &self,
        ek: &MlKem768EncapKey,
        m: &[u8; 32],
    ) -> Result<(MlKem768Ciphertext, MlKem768SharedSecret), &'static str> {
        validate_ek(&ek.0)?;
        let h_ek = sha3_256(&ek.0);
        let mut kr = sha3_512_parts(&[m, &h_ek]);
        let mut k = [0u8; 32];
        let mut r = [0u8; 32];
        k.copy_from_slice(&kr[..32]);
        r.copy_from_slice(&kr[32..]);
        kr.zeroize();
        let ct = kpke_encrypt(&ek.0, m, &r)?;
        r.zeroize();
        Ok((MlKem768Ciphertext(ct), MlKem768SharedSecret(k)))
    }

    fn decapsulate(
        &self,
        dk: &MlKem768DecapKey,
        ct: &MlKem768Ciphertext,
    ) -> Result<MlKem768SharedSecret, &'static str> {
        if dk.0.len() != MLKEM768_DK_LEN || ct.0.len() != MLKEM768_CT_LEN {
            return Err("invalid ML-KEM-768 key or ciphertext length");
        }
        let dk_pke = &dk.0[..384 * MLKEM_K];
        let ek_pke = &dk.0[384 * MLKEM_K..384 * MLKEM_K + MLKEM768_EK_LEN];
        let h_ek = &dk.0[384 * MLKEM_K + MLKEM768_EK_LEN..384 * MLKEM_K + MLKEM768_EK_LEN + 32];
        let z = &dk.0[384 * MLKEM_K + MLKEM768_EK_LEN + 32..];
        if !constant_time_eq(&sha3_256(ek_pke), h_ek) {
            return Err("corrupted ML-KEM-768 decapsulation key hash");
        }

        let mut m_prime = kpke_decrypt(dk_pke, &ct.0)?;
        let mut kr = sha3_512_parts(&[&m_prime, h_ek]);
        let mut k_prime = [0u8; 32];
        let mut r_prime = [0u8; 32];
        k_prime.copy_from_slice(&kr[..32]);
        r_prime.copy_from_slice(&kr[32..]);
        kr.zeroize();

        let mut k_bar = [0u8; 32];
        shake256_parts(&[z, &ct.0], &mut k_bar);

        let c_prime = kpke_encrypt(ek_pke, &m_prime, &r_prime)?;
        m_prime.zeroize();
        r_prime.zeroize();

        let matched = constant_time_eq(&ct.0, &c_prime);
        let mut out = [0u8; 32];
        let mask = std::hint::black_box(0u8.wrapping_sub(u8::from(matched)));
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = (k_prime[i] & mask) | (k_bar[i] & !mask);
        }
        k_prime.zeroize();
        k_bar.zeroize();
        Ok(MlKem768SharedSecret(out))
    }
}

fn validate_ek(ek: &[u8]) -> Result<([Poly; MLKEM_K], [u8; 32]), &'static str> {
    if ek.len() != MLKEM768_EK_LEN {
        return Err("invalid ML-KEM-768 encapsulation key length");
    }
    let t0 = decode_ek_poly_strict(&ek[0..384]).ok_or("non-canonical ek coeff")?;
    let t1 = decode_ek_poly_strict(&ek[384..768]).ok_or("non-canonical ek coeff")?;
    let t2 = decode_ek_poly_strict(&ek[768..1152]).ok_or("non-canonical ek coeff")?;
    let mut rho = [0u8; 32];
    rho.copy_from_slice(&ek[1152..1184]);
    Ok(([t0, t1, t2], rho))
}

fn kpke_keygen(d: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let mut expanded = sha3_512_parts(&[d, &[MLKEM_K as u8]]);
    let mut rho = [0u8; 32];
    let mut sigma = [0u8; 32];
    rho.copy_from_slice(&expanded[..32]);
    sigma.copy_from_slice(&expanded[32..]);
    expanded.zeroize();

    let mut s = [Poly::default(), Poly::default(), Poly::default()];
    let mut e = [Poly::default(), Poly::default(), Poly::default()];
    for (i, (si, ei)) in s.iter_mut().zip(e.iter_mut()).enumerate() {
        *si = sample_cbd2(&sigma, i as u8);
        si.ntt();
        *ei = sample_cbd2(&sigma, (MLKEM_K + i) as u8);
        ei.ntt();
    }
    sigma.zeroize();

    let mut ek = Vec::with_capacity(MLKEM768_EK_LEN);
    for (i, ei) in e.iter().enumerate() {
        let mut acc = ei.clone();
        for (j, sj) in s.iter().enumerate() {
            let a_ij = sample_ntt(&rho, j as u8, i as u8);
            acc = acc.add(&a_ij.mul_ntt(sj));
        }
        ek.extend_from_slice(&byte_encode(&acc.c, 12));
    }
    ek.extend_from_slice(&rho);

    let mut dk = Vec::with_capacity(384 * MLKEM_K);
    for si in &s {
        dk.extend_from_slice(&byte_encode(&si.c, 12));
    }
    (ek, dk)
}

fn kpke_encrypt(ek: &[u8], m: &[u8; 32], r: &[u8; 32]) -> Result<Vec<u8>, &'static str> {
    let (t_hat, rho) = validate_ek(ek)?;
    let mut y = [Poly::default(), Poly::default(), Poly::default()];
    let mut e1 = [Poly::default(), Poly::default(), Poly::default()];
    for (i, (yi, e1i)) in y.iter_mut().zip(e1.iter_mut()).enumerate() {
        *yi = sample_cbd2(r, i as u8);
        yi.ntt();
        *e1i = sample_cbd2(r, (MLKEM_K + i) as u8);
    }
    let e2 = sample_cbd2(r, (2 * MLKEM_K) as u8);

    let mut ct = Vec::with_capacity(MLKEM768_CT_LEN);
    for (i, e1i) in e1.iter().enumerate() {
        let mut u_i = Poly::default();
        for (j, yj) in y.iter().enumerate() {
            let a_ji = sample_ntt(&rho, i as u8, j as u8);
            u_i = u_i.add(&a_ji.mul_ntt(yj));
        }
        u_i.inv_ntt();
        u_i = u_i.add(e1i);
        let mut comp = [0u16; MLKEM_N];
        for (idx, slot) in comp.iter_mut().enumerate() {
            *slot = compress_d(u_i.c[idx], MLKEM_DU);
        }
        ct.extend_from_slice(&byte_encode(&comp, MLKEM_DU));
    }

    let mut v = Poly::default();
    for (tj, yj) in t_hat.iter().zip(y.iter()) {
        v = v.add(&tj.mul_ntt(yj));
    }
    v.inv_ntt();
    v = v.add(&e2);
    let mut m_bits = byte_decode(m, 1).ok_or("invalid message length")?;
    let mut mu = Poly::default();
    for (idx, slot) in mu.c.iter_mut().enumerate() {
        *slot = decompress_d(m_bits[idx], 1);
    }
    m_bits.zeroize();
    v = v.add(&mu);
    let mut v_comp = [0u16; MLKEM_N];
    for (idx, slot) in v_comp.iter_mut().enumerate() {
        *slot = compress_d(v.c[idx], MLKEM_DV);
    }
    ct.extend_from_slice(&byte_encode(&v_comp, MLKEM_DV));
    Ok(ct)
}

fn kpke_decrypt(dk_pke: &[u8], ct: &[u8]) -> Result<[u8; 32], &'static str> {
    if dk_pke.len() != 384 * MLKEM_K || ct.len() != MLKEM768_CT_LEN {
        return Err("invalid K-PKE lengths");
    }
    let mut acc = Poly::default();
    for i in 0..MLKEM_K {
        let u_comp = byte_decode(&ct[i * 320..(i + 1) * 320], MLKEM_DU).ok_or("u decode")?;
        let mut u_i = Poly::default();
        for (idx, slot) in u_i.c.iter_mut().enumerate() {
            *slot = decompress_d(u_comp[idx], MLKEM_DU);
        }
        u_i.ntt();
        let mut s_coeffs = byte_decode(&dk_pke[i * 384..(i + 1) * 384], 12).ok_or("s decode")?;
        let s_i = Poly { c: s_coeffs };
        s_coeffs.zeroize();
        acc = acc.add(&s_i.mul_ntt(&u_i));
    }
    acc.inv_ntt();

    let v_comp = byte_decode(&ct[960..1088], MLKEM_DV).ok_or("v decode")?;
    let mut v = Poly::default();
    for (idx, slot) in v.c.iter_mut().enumerate() {
        *slot = decompress_d(v_comp[idx], MLKEM_DV);
    }
    let w = v.sub(&acc);
    let mut bits = [0u16; MLKEM_N];
    for (idx, slot) in bits.iter_mut().enumerate() {
        *slot = compress_d(w.c[idx], 1);
    }
    let mut encoded = byte_encode(&bits, 1);
    bits.zeroize();
    let mut m = [0u8; 32];
    m.copy_from_slice(&encoded);
    encoded.zeroize();
    Ok(m)
}

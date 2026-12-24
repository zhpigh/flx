//! Pure-Rust zero-dependency GF(2^8) finite-field arithmetic and Gauss-Jordan matrix inversion
//! over primitive polynomial `x^8 + x^4 + x^3 + x^2 + 1 = 0x11D` for Cauchy FEC erasure coding.

use super::block::FecError;
use flx_core::VecMap;

const GF_PRIM_POLY: u16 = 0x11D;

const fn build_gf_tables() -> ([u8; 512], [u8; 256]) {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut x: u16 = 1;
    let mut i: usize = 0;
    while i < 255 {
        exp[i] = x as u8;
        log[x as usize] = i as u8;
        x <<= 1;
        if (x & 0x100) != 0 {
            x ^= GF_PRIM_POLY;
        }
        i += 1;
    }
    let mut j: usize = 0;
    while j < 255 {
        exp[255 + j] = exp[j];
        j += 1;
    }
    exp[510] = exp[0];
    exp[511] = exp[1];
    (exp, log)
}

const GF_TABLES: ([u8; 512], [u8; 256]) = build_gf_tables();

#[inline]
pub const fn gf_mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        GF_TABLES.0[(GF_TABLES.1[a as usize] as usize) + (GF_TABLES.1[b as usize] as usize)]
    }
}

#[inline]
pub const fn gf_inv(a: u8) -> u8 {
    if a == 0 {
        0
    } else {
        GF_TABLES.0[255 - (GF_TABLES.1[a as usize] as usize)]
    }
}

#[inline]
pub(crate) const fn cauchy_coeff(data_shards: u8, row: u8, col: u8) -> u8 {
    if row < data_shards {
        if row == col { 1 } else { 0 }
    } else {
        // Every k x k submatrix of [I_k ; C] with C[i, j] = 1 / ((k + i) ^ j) is invertible in GF(256).
        gf_inv(row ^ col)
    }
}

pub(crate) fn invert_gf256_matrix(mut mat: Vec<Vec<u8>>) -> Result<Vec<Vec<u8>>, FecError> {
    let n = mat.len();
    let mut inv = vec![vec![0u8; n]; n];
    for (i, row) in inv.iter_mut().enumerate() {
        row[i] = 1;
    }

    for col in 0..n {
        let pivot_row = (col..n)
            .find(|&r| mat[r][col] != 0)
            .ok_or(FecError::SingularMatrix)?;
        if pivot_row != col {
            mat.swap(col, pivot_row);
            inv.swap(col, pivot_row);
        }
        let inv_pivot = gf_inv(mat[col][col]);
        for c in 0..n {
            mat[col][c] = gf_mul(mat[col][c], inv_pivot);
            inv[col][c] = gf_mul(inv[col][c], inv_pivot);
        }
        for r in 0..n {
            if r == col {
                continue;
            }
            let factor = mat[r][col];
            if factor == 0 {
                continue;
            }
            for c in 0..n {
                mat[r][c] ^= gf_mul(factor, mat[col][c]);
                inv[r][c] ^= gf_mul(factor, inv[col][c]);
            }
        }
    }
    Ok(inv)
}

#[inline]
pub(crate) fn mul_add_slice(dst: &mut [u8], src: &[u8], coeff: u8) {
    if coeff == 0 {
        return;
    }
    if coeff == 1 {
        for (d, &s) in dst.iter_mut().zip(src.iter()) {
            *d ^= s;
        }
        return;
    }
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d ^= gf_mul(coeff, s);
    }
}

pub(crate) fn compute_checksum_prefix(data: &[u8]) -> [u8; 8] {
    let hash = blake3::hash(data);
    let mut prefix = [0u8; 8];
    prefix.copy_from_slice(&hash.as_bytes()[..8]);
    prefix
}

pub(crate) fn reconstruct_fec_block(
    block_id: u64,
    data_shards: u8,
    shard_len: usize,
    orig_len: usize,
    checksum_prefix: [u8; 8],
    shards: &VecMap<u8, Vec<u8>>,
) -> Result<Vec<u8>, FecError> {
    let k = data_shards as usize;
    let all_data_present = (0..data_shards).all(|i| shards.contains_key(&i));
    let mut out = Vec::with_capacity(k * shard_len);
    if all_data_present {
        for i in 0..data_shards {
            out.extend_from_slice(&shards.get(&i).expect("all data shards present")[..]);
        }
    } else {
        let selected: Vec<(u8, &[u8])> = shards
            .iter()
            .take(k)
            .map(|(&idx, data)| (idx, data.as_slice()))
            .collect();
        let mut matrix = vec![vec![0u8; k]; k];
        for (r, (shard_idx, _)) in selected.iter().enumerate() {
            for (c, cell) in matrix[r].iter_mut().enumerate() {
                *cell = cauchy_coeff(data_shards, *shard_idx, c as u8);
            }
        }
        let inv = invert_gf256_matrix(matrix)?;
        for inv_row in &inv {
            let mut recovered_shard = vec![0u8; shard_len];
            for (col, &coeff) in inv_row.iter().enumerate() {
                mul_add_slice(&mut recovered_shard, selected[col].1, coeff);
            }
            out.extend_from_slice(&recovered_shard);
        }
    }

    out.truncate(orig_len);
    if compute_checksum_prefix(&out) != checksum_prefix {
        return Err(FecError::IntegrityCheckFailed { block_id });
    }
    Ok(out)
}

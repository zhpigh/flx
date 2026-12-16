//! Pure-Rust FIPS 202 Keccak-f[1600] primitives (`SHA3-256`, `SHA3-512`, `SHAKE128`, `SHAKE256`)
//! for self-contained Apache-2.0 ML-KEM-768 without adding external crate dependencies.

use zeroize::Zeroize;

const RC: [u64; 24] = [
    0x0000_0000_0000_0001,
    0x0000_0000_0000_8082,
    0x8000_0000_0000_808a,
    0x8000_0000_8000_8000,
    0x0000_0000_0000_808b,
    0x0000_0000_8000_0001,
    0x8000_0000_8000_8081,
    0x8000_0000_0000_8009,
    0x0000_0000_0000_008a,
    0x0000_0000_0000_0088,
    0x0000_0000_8000_8009,
    0x0000_0000_8000_000a,
    0x0000_0000_8000_808b,
    0x8000_0000_0000_008b,
    0x8000_0000_0000_8089,
    0x8000_0000_0000_8003,
    0x8000_0000_0000_8002,
    0x8000_0000_0000_0080,
    0x0000_0000_0000_800a,
    0x8000_0000_8000_000a,
    0x8000_0000_8000_8081,
    0x8000_0000_0000_8080,
    0x0000_0000_8000_0001,
    0x8000_0000_8000_8008,
];

fn keccak_f1600(state: &mut [u64; 25]) {
    for &rc in &RC {
        // Theta
        let mut c = [0u64; 5];
        for (x, cx) in c.iter_mut().enumerate() {
            *cx = state[x] ^ state[x + 5] ^ state[x + 10] ^ state[x + 15] ^ state[x + 20];
        }
        for x in 0..5 {
            let d = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
            for y in 0..5 {
                state[x + 5 * y] ^= d;
            }
        }
        // Rho and Pi
        let mut current = state[1];
        let (mut x, mut y) = (1usize, 0usize);
        for t in 0..24u32 {
            let (nx, ny) = (y, (2 * x + 3 * y) % 5);
            let idx = nx + 5 * ny;
            let next = state[idx];
            let rot = ((t + 1) * (t + 2) / 2) % 64;
            state[idx] = current.rotate_left(rot);
            current = next;
            x = nx;
            y = ny;
        }
        // Chi
        for y in 0..5 {
            let base = 5 * y;
            let row = [
                state[base],
                state[base + 1],
                state[base + 2],
                state[base + 3],
                state[base + 4],
            ];
            for (x, &rx) in row.iter().enumerate() {
                state[base + x] = rx ^ ((!row[(x + 1) % 5]) & row[(x + 2) % 5]);
            }
        }
        // Iota
        state[0] ^= rc;
    }
}

/// Zeroize-on-drop Keccak sponge supporting incremental absorb and squeeze.
pub struct KeccakSponge {
    state: [u64; 25],
    rate: usize,
    pos: usize,
    squeezing: bool,
}

impl std::fmt::Debug for KeccakSponge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeccakSponge")
            .field("rate", &self.rate)
            .field("pos", &self.pos)
            .field("state", &"[REDACTED]")
            .finish()
    }
}

impl Drop for KeccakSponge {
    fn drop(&mut self) {
        self.state.zeroize();
    }
}

impl KeccakSponge {
    pub fn new(rate: usize) -> Self {
        Self {
            state: [0u64; 25],
            rate,
            pos: 0,
            squeezing: false,
        }
    }

    pub fn absorb(&mut self, data: &[u8]) {
        for &byte in data {
            let lane = self.pos / 8;
            let shift = (self.pos % 8) * 8;
            self.state[lane] ^= (byte as u64) << shift;
            self.pos += 1;
            if self.pos == self.rate {
                keccak_f1600(&mut self.state);
                self.pos = 0;
            }
        }
    }

    pub fn finalize_domain(&mut self, domain_sep: u8) {
        if self.squeezing {
            return;
        }
        let lane = self.pos / 8;
        let shift = (self.pos % 8) * 8;
        self.state[lane] ^= (domain_sep as u64) << shift;

        let last = self.rate - 1;
        let last_lane = last / 8;
        let last_shift = (last % 8) * 8;
        self.state[last_lane] ^= 0x80u64 << last_shift;

        keccak_f1600(&mut self.state);
        self.pos = 0;
        self.squeezing = true;
    }

    pub fn squeeze(&mut self, out: &mut [u8]) {
        for slot in out.iter_mut() {
            if self.pos == self.rate {
                keccak_f1600(&mut self.state);
                self.pos = 0;
            }
            let lane = self.pos / 8;
            let shift = (self.pos % 8) * 8;
            *slot = ((self.state[lane] >> shift) & 0xFF) as u8;
            self.pos += 1;
        }
    }
}

pub fn sha3_256(input: &[u8]) -> [u8; 32] {
    let mut sp = KeccakSponge::new(136);
    sp.absorb(input);
    sp.finalize_domain(0x06);
    let mut out = [0u8; 32];
    sp.squeeze(&mut out);
    out
}

pub fn sha3_512_parts(parts: &[&[u8]]) -> [u8; 64] {
    let mut sp = KeccakSponge::new(72);
    for p in parts {
        sp.absorb(p);
    }
    sp.finalize_domain(0x06);
    let mut out = [0u8; 64];
    sp.squeeze(&mut out);
    out
}

pub fn shake128_xof(parts: &[&[u8]]) -> KeccakSponge {
    let mut sp = KeccakSponge::new(168);
    for p in parts {
        sp.absorb(p);
    }
    sp.finalize_domain(0x1F);
    sp
}

pub fn shake256_parts(parts: &[&[u8]], out: &mut [u8]) {
    let mut sp = KeccakSponge::new(136);
    for p in parts {
        sp.absorb(p);
    }
    sp.finalize_domain(0x1F);
    sp.squeeze(out);
}

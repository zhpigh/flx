//! Wire framing for `RealtimeAv` systematic FEC datagrams sent over UDP.

use super::realtime::{
    REALTIME_FEC_MAX_SHARD_BYTES, RealtimeFecError, RealtimeFecProfile, validate_shard_len,
};

/// Wire magic for `RealtimeFecDatagram`.
pub const REALTIME_FEC_WIRE_MAGIC: [u8; 4] = *b"FLXF";

/// Wire-ready datagram framing for `RealtimeAv` systematic FEC shards over UDP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealtimeFecDatagram {
    pub group_id: u64,
    pub shard_index: u8,
    pub data_shards: u8,
    pub parity_shards: u8,
    pub payload: Vec<u8>,
}

impl RealtimeFecDatagram {
    /// Fixed header length: `magic(4) + group_id(8) + shard_idx(1) + k(1) + m(1) + len(4) = 19`.
    pub const HEADER_LEN: usize = 19;

    pub const fn is_parity(&self) -> bool {
        self.shard_index >= self.data_shards
    }

    pub fn encode(&self) -> Result<Vec<u8>, RealtimeFecError> {
        let k = self.data_shards as usize;
        let m = self.parity_shards as usize;
        let profile = RealtimeFecProfile::new(k, m)?;
        if (self.shard_index as usize) >= profile.total_shards() {
            return Err(RealtimeFecError::InvalidShardIndex {
                index: self.shard_index as usize,
                total: profile.total_shards(),
            });
        }
        validate_shard_len(self.shard_index as usize, self.payload.len())?;
        let mut out = Vec::with_capacity(Self::HEADER_LEN + self.payload.len());
        out.extend_from_slice(&REALTIME_FEC_WIRE_MAGIC);
        out.extend_from_slice(&self.group_id.to_be_bytes());
        out.push(self.shard_index);
        out.push(self.data_shards);
        out.push(self.parity_shards);
        out.extend_from_slice(&(self.payload.len() as u32).to_be_bytes());
        out.extend_from_slice(&self.payload);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, RealtimeFecError> {
        if bytes.len() < Self::HEADER_LEN {
            return Err(RealtimeFecError::MalformedDatagram("truncated header"));
        }
        if bytes[..4] != REALTIME_FEC_WIRE_MAGIC {
            return Err(RealtimeFecError::MalformedDatagram("invalid magic"));
        }
        let group_id = u64::from_be_bytes([
            bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9], bytes[10], bytes[11],
        ]);
        let shard_index = bytes[12];
        let data_shards = bytes[13];
        let parity_shards = bytes[14];
        let profile = RealtimeFecProfile::new(data_shards as usize, parity_shards as usize)?;
        if (shard_index as usize) >= profile.total_shards() {
            return Err(RealtimeFecError::InvalidShardIndex {
                index: shard_index as usize,
                total: profile.total_shards(),
            });
        }
        let payload_len = u32::from_be_bytes([bytes[15], bytes[16], bytes[17], bytes[18]]) as usize;
        if payload_len == 0 {
            return Err(RealtimeFecError::EmptyShard {
                index: shard_index as usize,
            });
        }
        if payload_len > REALTIME_FEC_MAX_SHARD_BYTES {
            return Err(RealtimeFecError::ShardTooLarge {
                len: payload_len,
                max: REALTIME_FEC_MAX_SHARD_BYTES,
            });
        }
        let expected_total = Self::HEADER_LEN
            .checked_add(payload_len)
            .ok_or(RealtimeFecError::MalformedDatagram("length overflow"))?;
        if bytes.len() != expected_total {
            return Err(RealtimeFecError::MalformedDatagram(
                "payload length mismatch",
            ));
        }
        Ok(Self {
            group_id,
            shard_index,
            data_shards,
            parity_shards,
            payload: bytes[Self::HEADER_LEN..].to_vec(),
        })
    }
}

//! Regression tests for Wave 72 P2-2:
//! Manually constructed invalid `RealtimeFecProfile` structs passed to `RealtimeFecCodec::new`
//! MUST return `Err(RealtimeFecError::InvalidParameters)` on both `encode_parity` and
//! `decode_shards` instead of panicking.

use flx_mesh::{RealtimeFecCodec, RealtimeFecError, RealtimeFecProfile};

#[test]
fn p2_2_unvalidated_realtime_fec_profile_returns_err_without_panic() {
    let invalid_profiles = [
        RealtimeFecProfile {
            data_shards: 0,
            parity_shards: 0,
            redundancy_bps: 0,
        },
        RealtimeFecProfile {
            data_shards: 0,
            parity_shards: 2,
            redundancy_bps: 2000,
        },
        RealtimeFecProfile {
            data_shards: 17,
            parity_shards: 0,
            redundancy_bps: 0,
        },
        RealtimeFecProfile {
            data_shards: 4,
            parity_shards: 9,
            redundancy_bps: 5000,
        },
        RealtimeFecProfile {
            data_shards: usize::MAX,
            parity_shards: 1,
            redundancy_bps: 0,
        },
    ];

    for profile in invalid_profiles {
        let codec = RealtimeFecCodec::new(profile);
        assert_eq!(
            codec.encode_parity(&[]),
            Err(RealtimeFecError::InvalidParameters {
                data_shards: profile.data_shards,
                parity_shards: profile.parity_shards,
            })
        );
        assert_eq!(
            codec.decode_shards(&[(0, b"payload".as_slice())]),
            Err(RealtimeFecError::InvalidParameters {
                data_shards: profile.data_shards,
                parity_shards: profile.parity_shards,
            })
        );
        assert_eq!(
            codec.decode_shards(&[]),
            Err(RealtimeFecError::InvalidParameters {
                data_shards: profile.data_shards,
                parity_shards: profile.parity_shards,
            })
        );
    }
}

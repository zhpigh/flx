//! Wave 47 P0-1 zero-mock negative regression test: `OriSyncChannel::rotate_epoch()` must
//! immediately advance `rx_epoch` and reset `replay_window` so stale epoch-1 frames from a
//! lost/revoked device fail with `OriSyncError::StaleEpoch`.

use flx_mesh::{
    OriCrdtStore, OriEntryPayload, OriNamespace, OriSyncChannel, OriSyncError, OriSyncFrame,
    OriSyncKey, SyncActorRole,
};

#[test]
fn p0_1_rotate_epoch_advances_rx_epoch_and_rejects_stale_epoch_frames_immediately() {
    let owner = "did:flx:owner:alice-w47";
    let key = OriSyncKey::from_master_secret(&[0x47u8; 32]);

    let mut store = OriCrdtStore::new(owner, "mac-host", 1_750_000_000_000).unwrap();
    store
        .put(
            OriNamespace::ClipboardHistory,
            "clip:w47",
            OriEntryPayload::Utf8Text {
                value: "delta-payload".into(),
            },
            SyncActorRole::Human,
            "human:alice",
            1_750_000_000_100,
        )
        .unwrap();
    let delta = store.export_full_delta();

    let mut channel = OriSyncChannel::new(owner, key.clone(), 1).unwrap();
    let stale_frame = OriSyncFrame::seal(&key, owner, 1, 1, &delta).unwrap();

    // Rotate epoch (e.g., on brain.device.revoke): epoch advances 1 -> 2.
    let new_epoch = channel.rotate_epoch();
    assert_eq!(new_epoch, 2);

    // Valid epoch-1 frame sealed by a lost/revoked device MUST immediately fail with StaleEpoch.
    let err = channel.open_frame(&stale_frame).unwrap_err();
    assert_eq!(err, OriSyncError::StaleEpoch);
    assert_eq!(channel.stats().stale_epochs_rejected, 1);

    // Fresh epoch-2 frame at seq=1 succeeds (replay_window was reset cleanly).
    let fresh_frame = OriSyncFrame::seal(&key, owner, 2, 1, &delta).unwrap();
    let opened = channel.open_frame(&fresh_frame).unwrap();
    assert_eq!(opened, delta);
    assert_eq!(channel.stats().frames_opened, 1);

    // Replaying the same epoch-2 seq=1 frame is still rejected.
    assert_eq!(
        channel.open_frame(&fresh_frame).unwrap_err(),
        OriSyncError::ReplayDetected
    );
}

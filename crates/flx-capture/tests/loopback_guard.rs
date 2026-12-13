use std::collections::HashMap;
use std::io::ErrorKind;

use flx_capture::{KillSwitch, MixedInboundHandle, MixedRoutingState};
use flx_core::{RoutingEngine, RoutingMode};

#[tokio::test]
async fn regression_p1_1_mixed_inbound_rejects_non_loopback_binds() {
    let make_state = || {
        MixedRoutingState::new(
            RoutingEngine::compile(&[], "direct"),
            RoutingMode::Rule,
            "direct",
            HashMap::new(),
        )
    };

    for bad in ["0.0.0.0:0", "[::]:0"] {
        let addr = bad.parse().unwrap();
        let err = MixedInboundHandle::start(addr, make_state(), KillSwitch::default())
            .await
            .unwrap_err();
        assert_eq!(
            err.kind(),
            ErrorKind::PermissionDenied,
            "expected PermissionDenied for {bad}"
        );
    }
}

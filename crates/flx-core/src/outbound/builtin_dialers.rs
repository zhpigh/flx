//! Built-in core `OutboundDialer` implementations (`direct`, `reject`, `socks5`, `http_connect`).

use std::sync::Arc;

use crate::config::{OutboundNode, OutboundProtocol};
use crate::outbound::dialer::{CryptoSuiteId, OutboundDialer, TransportPolymorph};
use crate::outbound::{
    DescriptorOutbound, DirectOutbound, HttpConnectOutbound, Outbound, OutboundError,
    RejectOutbound, Socks5Outbound,
};

#[derive(Debug, Default)]
pub struct DirectDialer;

impl OutboundDialer for DirectDialer {
    fn protocol_id(&self) -> &str {
        "direct"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("direct", CryptoSuiteId::None);
        d.supports_udp = true;
        d.tags = vec!["builtin".into(), "direct_egress".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(DirectOutbound::new(node.name.clone())))
    }
}

#[derive(Debug, Default)]
pub struct RejectDialer;

impl OutboundDialer for RejectDialer {
    fn protocol_id(&self) -> &str {
        "reject"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("reject", CryptoSuiteId::None);
        d.tags = vec!["builtin".into(), "fail_closed".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(RejectOutbound::new(node.name.clone())))
    }
}

#[derive(Debug, Default)]
pub struct Socks5Dialer;

impl OutboundDialer for Socks5Dialer {
    fn protocol_id(&self) -> &str {
        "socks5"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("socks5", CryptoSuiteId::None);
        d.tags = vec!["rfc1928".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(Socks5Outbound::new(
            node.name.clone(),
            node.server.clone(),
            node.port,
        )))
    }
}

#[derive(Debug, Default)]
pub struct HttpConnectDialer;

impl OutboundDialer for HttpConnectDialer {
    fn protocol_id(&self) -> &str {
        "http_connect"
    }

    fn descriptor(&self) -> TransportPolymorph {
        let mut d = TransportPolymorph::realtime("http_connect", CryptoSuiteId::None);
        d.tags = vec!["rfc9110".into()];
        d
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(HttpConnectOutbound::new(
            node.name.clone(),
            node.server.clone(),
            node.port,
        )))
    }
}

/// Helper to construct a fail-closed `DescriptorOutbound` for unregistered protocols.
pub fn descriptor_only_outbound(
    name: impl Into<String>,
    protocol: OutboundProtocol,
) -> Arc<dyn Outbound> {
    Arc::new(DescriptorOutbound {
        name: name.into(),
        protocol,
    })
}

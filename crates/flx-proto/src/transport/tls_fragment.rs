use std::collections::VecDeque;
use std::fmt;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{OutboundError, TargetAddr, Transport};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Sleep, sleep};

use crate::addr::fill_random;
pub use crate::transport::ech::{
    ECH_VERSION_DRAFT13_RFC, EchCipherSuite, EchConfig, MAX_ECH_CONFIG_LIST_BYTES, MAX_ECH_CONFIGS,
    encode_ech_config_list, parse_ech_config_list, parse_ech_config_list_base64,
};

/// Configuration for splitting outbound TLS ClientHello records across multiple TCP writes
/// to defeat SNI-inspecting DPI middleboxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TlsFragmentConfig {
    pub min_bytes: usize,
    pub max_bytes: usize,
    pub delay_ms: u64,
}

impl Default for TlsFragmentConfig {
    fn default() -> Self {
        Self {
            min_bytes: 16,
            max_bytes: 48,
            delay_ms: 5,
        }
    }
}

impl TlsFragmentConfig {
    pub fn new(min_bytes: usize, max_bytes: usize, delay_ms: u64) -> Self {
        let min = min_bytes.max(1);
        let max = max_bytes.max(min);
        Self {
            min_bytes: min,
            max_bytes: max,
            delay_ms,
        }
    }

    /// Parse shorthand strings such as `"true"`, `"16-48"`, or `"16-48,5"`.
    pub fn parse_spec(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("false") || trimmed == "0" || trimmed.is_empty() {
            return None;
        }
        if trimmed.eq_ignore_ascii_case("true") || trimmed == "1" {
            return Some(Self::default());
        }
        let (range_part, delay_ms) = match trimmed.split_once(',') {
            Some((r, d)) => (r.trim(), d.trim().parse::<u64>().ok()?),
            None => (trimmed, Self::default().delay_ms),
        };
        let (lo, hi) = match range_part.split_once('-') {
            Some((a, b)) => (
                a.trim().parse::<usize>().ok()?,
                b.trim().parse::<usize>().ok()?,
            ),
            None => {
                let n = range_part.parse::<usize>().ok()?;
                (n, n)
            }
        };
        if lo == 0 || hi == 0 {
            return None;
        }
        Some(Self::new(lo, hi, delay_ms))
    }

    fn split_payload(&self, buf: &[u8]) -> VecDeque<Vec<u8>> {
        let mut fragments = VecDeque::new();
        let min = self.min_bytes.max(1);
        let max = self.max_bytes.max(min);
        let span = max - min;
        let mut offset = 0usize;
        while offset < buf.len() {
            let rem = buf.len() - offset;
            let chunk_len = if rem <= min {
                rem
            } else if span == 0 {
                min.min(rem)
            } else {
                let mut rnd = [0u8; 2];
                let _ = fill_random(&mut rnd);
                let delta = (u16::from_le_bytes(rnd) as usize) % (span + 1);
                (min + delta).min(rem)
            };
            fragments.push_back(buf[offset..offset + chunk_len].to_vec());
            offset += chunk_len;
        }
        fragments
    }
}

enum FragmentWriteState {
    Initial,
    Fragmenting {
        fragments: VecDeque<Vec<u8>>,
        cur_pos: usize,
        total_len: usize,
        wait: Option<Pin<Box<Sleep>>>,
    },
    Passthrough,
}

/// Transparent `AsyncRead + AsyncWrite` wrapper that detects an outbound TLS Handshake record
/// (`0x16 0x03 ...`, e.g. ClientHello) on the first write and splits it into multiple TCP writes
/// with optional inter-fragment delay; all subsequent writes and non-TLS traffic pass through zero-copy.
pub struct TlsFragmentStream<S> {
    inner: S,
    config: TlsFragmentConfig,
    state: FragmentWriteState,
}

impl<S: fmt::Debug> fmt::Debug for TlsFragmentStream<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TlsFragmentStream")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl<S> TlsFragmentStream<S> {
    pub fn new(inner: S, config: TlsFragmentConfig) -> Self {
        Self {
            inner,
            config,
            state: FragmentWriteState::Initial,
        }
    }

    pub fn into_inner(self) -> S {
        self.inner
    }

    fn is_tls_client_hello_record(buf: &[u8]) -> bool {
        // TLS Record: ContentType::Handshake (0x16), LegacyVersion major 0x03, minor 0x00..=0x04
        buf.len() >= 5 && buf[0] == 0x16 && buf[1] == 0x03 && buf[2] <= 0x04
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for TlsFragmentStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<Result<(), Error>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> TlsFragmentStream<S> {
    fn poll_drain_fragments(&mut self, cx: &mut Context<'_>) -> Poll<Result<usize, Error>> {
        loop {
            let FragmentWriteState::Fragmenting {
                fragments,
                cur_pos,
                total_len,
                wait,
            } = &mut self.state
            else {
                return Poll::Ready(Ok(0));
            };

            if let Some(timer) = wait.as_mut() {
                match timer.as_mut().poll(cx) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(()) => *wait = None,
                }
            }

            let Some(front) = fragments.front() else {
                let done = *total_len;
                self.state = FragmentWriteState::Passthrough;
                return Poll::Ready(Ok(done));
            };

            match Pin::new(&mut self.inner).poll_write(cx, &front[*cur_pos..]) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(Error::new(
                        ErrorKind::WriteZero,
                        "tls fragment write zero",
                    )));
                }
                Poll::Ready(Ok(n)) => {
                    *cur_pos += n;
                    if *cur_pos >= front.len() {
                        fragments.pop_front();
                        *cur_pos = 0;
                        if !fragments.is_empty() && self.config.delay_ms > 0 {
                            *wait =
                                Some(Box::pin(sleep(Duration::from_millis(self.config.delay_ms))));
                        }
                    }
                }
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for TlsFragmentStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Error>> {
        let this = &mut *self;
        match this.state {
            FragmentWriteState::Passthrough => Pin::new(&mut this.inner).poll_write(cx, buf),
            FragmentWriteState::Fragmenting { .. } => this.poll_drain_fragments(cx),
            FragmentWriteState::Initial => {
                if Self::is_tls_client_hello_record(buf) && buf.len() > this.config.min_bytes {
                    let fragments = this.config.split_payload(buf);
                    this.state = FragmentWriteState::Fragmenting {
                        fragments,
                        cur_pos: 0,
                        total_len: buf.len(),
                        wait: None,
                    };
                    this.poll_drain_fragments(cx)
                } else {
                    this.state = FragmentWriteState::Passthrough;
                    Pin::new(&mut this.inner).poll_write(cx, buf)
                }
            }
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        let this = &mut *self;
        if matches!(this.state, FragmentWriteState::Fragmenting { .. }) {
            match this.poll_drain_fragments(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(_)) => {}
            }
        }
        Pin::new(&mut this.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        match self.as_mut().poll_flush(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {}
        }
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Composable `Transport` wrapping an inner transport stream in `TlsFragmentStream`.
#[derive(Debug)]
pub struct TlsFragmentTransport {
    inner: Arc<dyn Transport>,
    config: TlsFragmentConfig,
}

impl TlsFragmentTransport {
    pub fn over_tcp(config: TlsFragmentConfig) -> Self {
        Self::new(Arc::new(TcpTransport), config)
    }

    pub fn new(inner: Arc<dyn Transport>, config: TlsFragmentConfig) -> Self {
        Self { inner, config }
    }

    pub fn config(&self) -> TlsFragmentConfig {
        self.config
    }
}

impl Transport for TlsFragmentTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let stream = self.inner.dial(addr).await?;
            Ok(Box::new(TlsFragmentStream::new(stream, self.config)) as BoxedStream)
        })
    }
}

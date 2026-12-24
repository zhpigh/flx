//! WebSocket Early Data (`?ed=N`) lazy-upgrade stream adapter.

use std::fmt;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::task::{Context, Poll};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flx_core::outbound::BoxedStream;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::transport::ws::verify_ws_101_response;
use crate::transport::ws_stream::WsStream;

enum EarlyState {
    PendingUpgrade {
        inner: Option<BoxedStream>,
        req_prefix: String,
        early_header: String,
        expected_accept: String,
        max_early_data: usize,
    },
    Handshaking {
        inner: Option<BoxedStream>,
        req_bytes: Vec<u8>,
        req_pos: usize,
        expected_accept: String,
        resp_buf: Vec<u8>,
    },
    Ready(WsStream<BoxedStream>),
}

pub(crate) struct WsEarlyDataStream {
    state: EarlyState,
}

impl fmt::Debug for WsEarlyDataStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WsEarlyDataStream").finish_non_exhaustive()
    }
}

impl WsEarlyDataStream {
    pub(crate) fn new(
        inner: BoxedStream,
        req_prefix: String,
        early_header: String,
        expected_accept: String,
        max_early_data: usize,
    ) -> Self {
        Self {
            state: EarlyState::PendingUpgrade {
                inner: Some(inner),
                req_prefix,
                early_header,
                expected_accept,
                max_early_data,
            },
        }
    }

    fn begin_handshake(&mut self, early_bytes: &[u8]) {
        if let EarlyState::PendingUpgrade {
            inner,
            req_prefix,
            early_header,
            expected_accept,
            ..
        } = &mut self.state
        {
            let mut req = req_prefix.clone();
            if !early_bytes.is_empty() {
                req.push_str(early_header);
                req.push_str(": ");
                req.push_str(&URL_SAFE_NO_PAD.encode(early_bytes));
                req.push_str("\r\n");
            }
            req.push_str("\r\n");
            let stream = inner.take();
            let accept = expected_accept.clone();
            self.state = EarlyState::Handshaking {
                inner: stream,
                req_bytes: req.into_bytes(),
                req_pos: 0,
                expected_accept: accept,
                resp_buf: Vec::with_capacity(256),
            };
        }
    }

    fn poll_flush_upgrade_req(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        if let EarlyState::Handshaking {
            inner,
            req_bytes,
            req_pos,
            ..
        } = &mut self.state
        {
            let Some(stream) = inner.as_mut() else {
                return Poll::Ready(Err(Error::new(ErrorKind::BrokenPipe, "missing ws stream")));
            };
            while *req_pos < req_bytes.len() {
                match Pin::new(stream.as_mut()).poll_write(cx, &req_bytes[*req_pos..]) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(0)) => {
                        return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "ws ed write 0")));
                    }
                    Poll::Ready(Ok(n)) => *req_pos += n,
                }
            }
            match Pin::new(stream.as_mut()).poll_flush(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {}
            }
        }
        Poll::Ready(Ok(()))
    }

    fn poll_complete_handshake(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        if matches!(self.state, EarlyState::PendingUpgrade { .. }) {
            self.begin_handshake(&[]);
        }
        match self.poll_flush_upgrade_req(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {}
        }
        if let EarlyState::Handshaking {
            inner,
            expected_accept,
            resp_buf,
            ..
        } = &mut self.state
        {
            let Some(stream) = inner.as_mut() else {
                return Poll::Ready(Err(Error::new(ErrorKind::BrokenPipe, "missing ws stream")));
            };
            while !resp_buf.ends_with(b"\r\n\r\n") {
                if resp_buf.len() >= 8192 {
                    return Poll::Ready(Err(Error::new(
                        ErrorKind::InvalidData,
                        "WS upgrade response exceeded 8 KiB",
                    )));
                }
                let mut byte = [0u8; 1];
                let mut rb = ReadBuf::new(&mut byte);
                match Pin::new(stream.as_mut()).poll_read(cx, &mut rb) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(())) => {
                        if rb.filled().is_empty() {
                            return Poll::Ready(Err(Error::new(
                                ErrorKind::UnexpectedEof,
                                "EOF during WS early-data 101 response",
                            )));
                        }
                        resp_buf.push(byte[0]);
                    }
                }
            }
            verify_ws_101_response(resp_buf, expected_accept)?;
            let stream = inner.take().expect("ws stream present");
            self.state = EarlyState::Ready(WsStream::new(stream, true));
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncRead for WsEarlyDataStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        dst: &mut ReadBuf<'_>,
    ) -> Poll<Result<(), Error>> {
        match self.poll_complete_handshake(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {}
        }
        match &mut self.state {
            EarlyState::Ready(ws) => Pin::new(ws).poll_read(cx, dst),
            _ => unreachable!(),
        }
    }
}

impl AsyncWrite for WsEarlyDataStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Error>> {
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if let EarlyState::PendingUpgrade { max_early_data, .. } = &self.state {
            let early_len = buf.len().min(*max_early_data);
            self.begin_handshake(&buf[..early_len]);
            let _ = self.poll_flush_upgrade_req(cx)?;
            return Poll::Ready(Ok(early_len));
        }
        match self.poll_complete_handshake(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {}
        }
        match &mut self.state {
            EarlyState::Ready(ws) => Pin::new(ws).poll_write(cx, buf),
            _ => unreachable!(),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        match self.state {
            EarlyState::PendingUpgrade { .. } => Poll::Ready(Ok(())),
            EarlyState::Handshaking { .. } => self.poll_flush_upgrade_req(cx),
            EarlyState::Ready(ref mut ws) => Pin::new(ws).poll_flush(cx),
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        match self.poll_complete_handshake(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {}
        }
        match &mut self.state {
            EarlyState::Ready(ws) => Pin::new(ws).poll_shutdown(cx),
            _ => unreachable!(),
        }
    }
}

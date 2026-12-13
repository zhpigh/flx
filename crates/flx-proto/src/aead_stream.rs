use std::fmt;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::task::{Context, Poll};

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::aead::{
    AEAD_TAG_LEN, AeadCipher, MAX_CHUNK_PAYLOAD, hkdf_sha1_subkey, increment_nonce_le,
};

#[derive(Debug)]
enum ReadPhase {
    /// Lazy response-salt phase for standard Shadowsocks AEAD servers that emit `resp_salt`
    /// only after receiving client request data.
    Salt {
        buf: Vec<u8>,
        pos: usize,
        master_key: Vec<u8>,
    },
    Length {
        buf: [u8; 2 + AEAD_TAG_LEN],
        pos: usize,
    },
    Payload {
        buf: Vec<u8>,
        pos: usize,
    },
}

/// Async chunked AEAD stream (`[enc(len_be) | tag][enc(payload) | tag]`) used by SS & SS2022.
pub struct AeadChunkStream<S> {
    inner: S,
    cipher: AeadCipher,
    enc_key: LessSafeKey,
    dec_key: Option<LessSafeKey>,
    enc_nonce: [u8; 12],
    dec_nonce: [u8; 12],
    read_phase: ReadPhase,
    plain_buf: Vec<u8>,
    plain_pos: usize,
    write_buf: Vec<u8>,
    write_pos: usize,
}

impl<S: fmt::Debug> fmt::Debug for AeadChunkStream<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AeadChunkStream")
            .field("cipher", &self.cipher)
            .field("dec_key_ready", &self.dec_key.is_some())
            .finish_non_exhaustive()
    }
}

impl<S> AeadChunkStream<S> {
    pub fn new(
        inner: S,
        cipher: AeadCipher,
        enc_key_bytes: &[u8],
        dec_key_bytes: &[u8],
        enc_nonce: [u8; 12],
        dec_nonce: [u8; 12],
        initial_plain: Vec<u8>,
    ) -> Result<Self, Error> {
        let enc_key = LessSafeKey::new(
            UnboundKey::new(cipher.ring_alg(), enc_key_bytes)
                .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid enc key"))?,
        );
        let dec_key = LessSafeKey::new(
            UnboundKey::new(cipher.ring_alg(), dec_key_bytes)
                .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid dec key"))?,
        );
        Ok(Self {
            inner,
            cipher,
            enc_key,
            dec_key: Some(dec_key),
            enc_nonce,
            dec_nonce,
            read_phase: ReadPhase::Length {
                buf: [0u8; 2 + AEAD_TAG_LEN],
                pos: 0,
            },
            plain_buf: initial_plain,
            plain_pos: 0,
            write_buf: Vec::new(),
            write_pos: 0,
        })
    }

    /// Create an AEAD stream that defers reading the server's response salt until the first
    /// `AsyncRead::poll_read`, preventing deadlocks with standard Shadowsocks AEAD servers.
    pub fn new_lazy_ss_salt(
        inner: S,
        cipher: AeadCipher,
        enc_key_bytes: &[u8],
        master_key: Vec<u8>,
        enc_nonce: [u8; 12],
    ) -> Result<Self, Error> {
        let enc_key = LessSafeKey::new(
            UnboundKey::new(cipher.ring_alg(), enc_key_bytes)
                .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid enc key"))?,
        );
        Ok(Self {
            inner,
            cipher,
            enc_key,
            dec_key: None,
            enc_nonce,
            dec_nonce: [0u8; 12],
            read_phase: ReadPhase::Salt {
                buf: vec![0u8; cipher.salt_len()],
                pos: 0,
                master_key,
            },
            plain_buf: Vec::new(),
            plain_pos: 0,
            write_buf: Vec::new(),
            write_pos: 0,
        })
    }

    fn encrypt_chunk(&mut self, plaintext: &[u8]) -> Result<(), Error> {
        let len_u16 = plaintext.len() as u16;
        let mut len_block = len_u16.to_be_bytes().to_vec();
        self.enc_key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(self.enc_nonce),
                Aad::empty(),
                &mut len_block,
            )
            .map_err(|_| Error::other("chunk length seal failed"))?;
        increment_nonce_le(&mut self.enc_nonce);

        let mut body = plaintext.to_vec();
        self.enc_key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(self.enc_nonce),
                Aad::empty(),
                &mut body,
            )
            .map_err(|_| Error::other("chunk body seal failed"))?;
        increment_nonce_le(&mut self.enc_nonce);

        self.write_buf.clear();
        self.write_buf.extend_from_slice(&len_block);
        self.write_buf.extend_from_slice(&body);
        self.write_pos = 0;
        Ok(())
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for AeadChunkStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        dst: &mut ReadBuf<'_>,
    ) -> Poll<Result<(), Error>> {
        let this = &mut *self;
        loop {
            if this.plain_pos < this.plain_buf.len() {
                let avail = &this.plain_buf[this.plain_pos..];
                let n = avail.len().min(dst.remaining());
                dst.put_slice(&avail[..n]);
                this.plain_pos += n;
                if this.plain_pos == this.plain_buf.len() {
                    this.plain_buf.clear();
                    this.plain_pos = 0;
                }
                return Poll::Ready(Ok(()));
            }

            match &mut this.read_phase {
                ReadPhase::Salt {
                    buf,
                    pos,
                    master_key,
                } => {
                    let mut rb = ReadBuf::new(&mut buf[*pos..]);
                    match Pin::new(&mut this.inner).poll_read(cx, &mut rb) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                        Poll::Ready(Ok(())) => {
                            let n = rb.filled().len();
                            if n == 0 {
                                if *pos == 0 {
                                    return Poll::Ready(Ok(()));
                                }
                                return Poll::Ready(Err(Error::new(
                                    ErrorKind::UnexpectedEof,
                                    "truncated AEAD response salt",
                                )));
                            }
                            *pos += n;
                            if *pos == buf.len() {
                                let dec_key_bytes =
                                    hkdf_sha1_subkey(master_key, buf, this.cipher.key_len())?;
                                let dec_key = LessSafeKey::new(
                                    UnboundKey::new(this.cipher.ring_alg(), &dec_key_bytes)
                                        .map_err(|_| {
                                            Error::new(
                                                ErrorKind::InvalidInput,
                                                "invalid derived dec key",
                                            )
                                        })?,
                                );
                                this.dec_key = Some(dec_key);
                                this.dec_nonce = [0u8; 12];
                                this.read_phase = ReadPhase::Length {
                                    buf: [0u8; 2 + AEAD_TAG_LEN],
                                    pos: 0,
                                };
                            }
                        }
                    }
                }
                ReadPhase::Length { buf, pos } => {
                    let mut rb = ReadBuf::new(&mut buf[*pos..]);
                    match Pin::new(&mut this.inner).poll_read(cx, &mut rb) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                        Poll::Ready(Ok(())) => {
                            let n = rb.filled().len();
                            if n == 0 {
                                if *pos == 0 {
                                    return Poll::Ready(Ok(()));
                                }
                                return Poll::Ready(Err(Error::new(
                                    ErrorKind::UnexpectedEof,
                                    "truncated AEAD length header",
                                )));
                            }
                            *pos += n;
                            if *pos == buf.len() {
                                let Some(ref dec_key) = this.dec_key else {
                                    return Poll::Ready(Err(Error::other(
                                        "AEAD dec key missing before length decode",
                                    )));
                                };
                                let mut raw = *buf;
                                let plain_len = dec_key
                                    .open_in_place(
                                        Nonce::assume_unique_for_key(this.dec_nonce),
                                        Aad::empty(),
                                        &mut raw,
                                    )
                                    .map_err(|_| {
                                        Error::new(
                                            ErrorKind::InvalidData,
                                            "AEAD length tag mismatch",
                                        )
                                    })?;
                                increment_nonce_le(&mut this.dec_nonce);
                                let payload_len =
                                    u16::from_be_bytes([plain_len[0], plain_len[1]]) as usize;
                                if payload_len > MAX_CHUNK_PAYLOAD {
                                    return Poll::Ready(Err(Error::new(
                                        ErrorKind::InvalidData,
                                        "AEAD chunk length exceeds 0x3FFF cap",
                                    )));
                                }
                                let total = payload_len + AEAD_TAG_LEN;
                                this.read_phase = ReadPhase::Payload {
                                    buf: vec![0u8; total],
                                    pos: 0,
                                };
                            }
                        }
                    }
                }
                ReadPhase::Payload { buf, pos } => {
                    let mut rb = ReadBuf::new(&mut buf[*pos..]);
                    match Pin::new(&mut this.inner).poll_read(cx, &mut rb) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                        Poll::Ready(Ok(())) => {
                            let n = rb.filled().len();
                            if n == 0 {
                                return Poll::Ready(Err(Error::new(
                                    ErrorKind::UnexpectedEof,
                                    "truncated AEAD payload chunk",
                                )));
                            }
                            *pos += n;
                            if *pos == buf.len() {
                                let Some(ref dec_key) = this.dec_key else {
                                    return Poll::Ready(Err(Error::other(
                                        "AEAD dec key missing before payload decode",
                                    )));
                                };
                                let mut raw = std::mem::take(buf);
                                let plain_slice = dec_key
                                    .open_in_place(
                                        Nonce::assume_unique_for_key(this.dec_nonce),
                                        Aad::empty(),
                                        &mut raw,
                                    )
                                    .map_err(|_| {
                                        Error::new(
                                            ErrorKind::InvalidData,
                                            "AEAD payload tag mismatch",
                                        )
                                    })?;
                                let plain_len = plain_slice.len();
                                increment_nonce_le(&mut this.dec_nonce);
                                raw.truncate(plain_len);
                                this.plain_buf = raw;
                                this.plain_pos = 0;
                                this.read_phase = ReadPhase::Length {
                                    buf: [0u8; 2 + AEAD_TAG_LEN],
                                    pos: 0,
                                };
                            }
                        }
                    }
                }
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for AeadChunkStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Error>> {
        let this = &mut *self;
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        while this.write_pos < this.write_buf.len() {
            match Pin::new(&mut this.inner).poll_write(cx, &this.write_buf[this.write_pos..]) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "write zero")));
                }
                Poll::Ready(Ok(n)) => this.write_pos += n,
            }
        }
        let chunk_len = buf.len().min(MAX_CHUNK_PAYLOAD);
        this.encrypt_chunk(&buf[..chunk_len])?;
        while this.write_pos < this.write_buf.len() {
            match Pin::new(&mut this.inner).poll_write(cx, &this.write_buf[this.write_pos..]) {
                Poll::Pending => return Poll::Ready(Ok(chunk_len)),
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "write zero")));
                }
                Poll::Ready(Ok(n)) => this.write_pos += n,
            }
        }
        Poll::Ready(Ok(chunk_len))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        let this = &mut *self;
        while this.write_pos < this.write_buf.len() {
            match Pin::new(&mut this.inner).poll_write(cx, &this.write_buf[this.write_pos..]) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "write zero")));
                }
                Poll::Ready(Ok(n)) => this.write_pos += n,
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

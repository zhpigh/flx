use std::fmt;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::task::{Context, Poll, ready};

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::aead::{
    AEAD_TAG_LEN, AeadCipher, MAX_CHUNK_PAYLOAD, hkdf_sha1_subkey, increment_nonce_le,
};

#[derive(Debug)]
enum ReadPhase {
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
    Poisoned,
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
    poisoned: bool,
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
            .field("poisoned", &self.poisoned)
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
            poisoned: false,
            plain_buf: initial_plain,
            plain_pos: 0,
            write_buf: Vec::new(),
            write_pos: 0,
        })
    }

    /// Defer reading server `resp_salt` until first `AsyncRead::poll_read` (standard SS AEAD interop).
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
            poisoned: false,
            plain_buf: Vec::new(),
            plain_pos: 0,
            write_buf: Vec::new(),
            write_pos: 0,
        })
    }

    fn poison(&mut self, msg: &'static str) -> Error {
        self.poisoned = true;
        self.read_phase = ReadPhase::Poisoned;
        self.plain_buf.clear();
        self.plain_pos = 0;
        self.write_buf.clear();
        self.write_pos = 0;
        Error::new(ErrorKind::InvalidData, msg)
    }

    fn encrypt_chunk(&mut self, plaintext: &[u8]) -> Result<(), Error> {
        let mut len_block = (plaintext.len() as u16).to_be_bytes().to_vec();
        let mut next_nonce = self.enc_nonce;
        self.enc_key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(next_nonce),
                Aad::empty(),
                &mut len_block,
            )
            .map_err(|_| self.poison("chunk length seal failed"))?;
        if increment_nonce_le(&mut next_nonce).is_err() {
            return Err(self.poison("AEAD encrypt nonce counter exhausted"));
        }

        let mut body = plaintext.to_vec();
        self.enc_key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(next_nonce),
                Aad::empty(),
                &mut body,
            )
            .map_err(|_| self.poison("chunk body seal failed"))?;
        if increment_nonce_le(&mut next_nonce).is_err() {
            return Err(self.poison("AEAD encrypt nonce counter exhausted"));
        }
        self.enc_nonce = next_nonce;
        self.write_buf.clear();
        self.write_buf.extend_from_slice(&len_block);
        self.write_buf.extend_from_slice(&body);
        self.write_pos = 0;
        Ok(())
    }

    fn finish_salt(&mut self, salt: &[u8], master_key: &[u8]) -> Result<(), Error> {
        let key_bytes = hkdf_sha1_subkey(master_key, salt, self.cipher.key_len())?;
        let dec_key = LessSafeKey::new(
            UnboundKey::new(self.cipher.ring_alg(), &key_bytes)
                .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid dec key"))?,
        );
        self.dec_key = Some(dec_key);
        self.dec_nonce = [0u8; 12];
        self.read_phase = ReadPhase::Length {
            buf: [0u8; 2 + AEAD_TAG_LEN],
            pos: 0,
        };
        Ok(())
    }

    fn finish_length(&mut self, mut raw: [u8; 2 + AEAD_TAG_LEN]) -> Result<(), Error> {
        let Some(ref dec_key) = self.dec_key else {
            return Err(self.poison("AEAD dec key missing"));
        };
        let Ok(plain_len) = dec_key.open_in_place(
            Nonce::assume_unique_for_key(self.dec_nonce),
            Aad::empty(),
            &mut raw,
        ) else {
            return Err(self.poison("AEAD length tag mismatch"));
        };
        let payload_len = u16::from_be_bytes([plain_len[0], plain_len[1]]) as usize;
        if increment_nonce_le(&mut self.dec_nonce).is_err() {
            return Err(self.poison("AEAD decrypt nonce counter exhausted"));
        }
        if payload_len > MAX_CHUNK_PAYLOAD {
            return Err(self.poison("AEAD chunk length exceeds 0x3FFF cap"));
        }
        self.read_phase = ReadPhase::Payload {
            buf: vec![0u8; payload_len + AEAD_TAG_LEN],
            pos: 0,
        };
        Ok(())
    }

    fn finish_payload(&mut self, mut raw: Vec<u8>) -> Result<(), Error> {
        let Some(ref dec_key) = self.dec_key else {
            return Err(self.poison("AEAD dec key missing"));
        };
        let Ok(plain_slice) = dec_key.open_in_place(
            Nonce::assume_unique_for_key(self.dec_nonce),
            Aad::empty(),
            &mut raw,
        ) else {
            return Err(self.poison("AEAD payload tag mismatch"));
        };
        let plain_len = plain_slice.len();
        if increment_nonce_le(&mut self.dec_nonce).is_err() {
            return Err(self.poison("AEAD decrypt nonce counter exhausted"));
        }
        raw.truncate(plain_len);
        self.plain_buf = raw;
        self.plain_pos = 0;
        self.read_phase = ReadPhase::Length {
            buf: [0u8; 2 + AEAD_TAG_LEN],
            pos: 0,
        };
        Ok(())
    }
}

fn poll_fill_buf<S: AsyncRead + Unpin>(
    inner: &mut S,
    cx: &mut Context<'_>,
    buf: &mut [u8],
    pos: &mut usize,
    allow_clean_eof: bool,
    eof_msg: &'static str,
) -> Poll<Result<bool, Error>> {
    while *pos < buf.len() {
        let mut rb = ReadBuf::new(&mut buf[*pos..]);
        match Pin::new(&mut *inner).poll_read(cx, &mut rb) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {
                let n = rb.filled().len();
                if n == 0 {
                    return if allow_clean_eof && *pos == 0 {
                        Poll::Ready(Ok(false))
                    } else {
                        Poll::Ready(Err(Error::new(ErrorKind::UnexpectedEof, eof_msg)))
                    };
                }
                *pos += n;
            }
        }
    }
    Poll::Ready(Ok(true))
}

impl<S: AsyncRead + Unpin> AsyncRead for AeadChunkStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        dst: &mut ReadBuf<'_>,
    ) -> Poll<Result<(), Error>> {
        let this = &mut *self;
        if this.poisoned {
            return Poll::Ready(Err(poisoned_err()));
        }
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
                    if !ready!(poll_fill_buf(
                        &mut this.inner,
                        cx,
                        buf,
                        pos,
                        true,
                        "truncated salt"
                    ))? {
                        return Poll::Ready(Ok(()));
                    }
                    let salt = std::mem::take(buf);
                    let mk = std::mem::take(master_key);
                    this.finish_salt(&salt, &mk)?;
                }
                ReadPhase::Length { buf, pos } => {
                    if !ready!(poll_fill_buf(
                        &mut this.inner,
                        cx,
                        buf,
                        pos,
                        true,
                        "truncated length"
                    ))? {
                        return Poll::Ready(Ok(()));
                    }
                    let raw = *buf;
                    this.finish_length(raw)?;
                }
                ReadPhase::Payload { buf, pos } => {
                    if !ready!(poll_fill_buf(
                        &mut this.inner,
                        cx,
                        buf,
                        pos,
                        false,
                        "truncated payload"
                    ))? {
                        return Poll::Ready(Ok(()));
                    }
                    let raw = std::mem::take(buf);
                    this.finish_payload(raw)?;
                }
                ReadPhase::Poisoned => return Poll::Ready(Err(poisoned_err())),
            }
        }
    }
}

fn poisoned_err() -> Error {
    Error::new(ErrorKind::InvalidData, "AEAD stream poisoned")
}

impl<S: AsyncWrite + Unpin> AeadChunkStream<S> {
    fn poll_drain_write(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        while self.write_pos < self.write_buf.len() {
            match Pin::new(&mut self.inner).poll_write(cx, &self.write_buf[self.write_pos..]) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "write zero")));
                }
                Poll::Ready(Ok(n)) => self.write_pos += n,
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for AeadChunkStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Error>> {
        let this = &mut *self;
        if this.poisoned {
            return Poll::Ready(Err(poisoned_err()));
        }
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        ready!(this.poll_drain_write(cx))?;
        let chunk_len = buf.len().min(MAX_CHUNK_PAYLOAD);
        this.encrypt_chunk(&buf[..chunk_len])?;
        match this.poll_drain_write(cx) {
            Poll::Pending | Poll::Ready(Ok(())) => Poll::Ready(Ok(chunk_len)),
            Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        let this = &mut *self;
        if this.poisoned {
            return Poll::Ready(Err(poisoned_err()));
        }
        ready!(this.poll_drain_write(cx))?;
        Pin::new(&mut this.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        ready!(self.as_mut().poll_flush(cx))?;
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

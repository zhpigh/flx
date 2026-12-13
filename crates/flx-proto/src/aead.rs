use std::fmt;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::task::{Context, Poll};

use md5::{Digest, Md5};
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

pub const AEAD_TAG_LEN: usize = 16;
pub const MAX_CHUNK_PAYLOAD: usize = 0x3FFF;

/// Supported AEAD algorithms across Shadowsocks, SS2022, and VMess.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AeadCipher {
    Aes128Gcm,
    Aes256Gcm,
    ChaCha20Poly1305,
}

impl AeadCipher {
    pub const fn key_len(self) -> usize {
        match self {
            Self::Aes128Gcm => 16,
            Self::Aes256Gcm | Self::ChaCha20Poly1305 => 32,
        }
    }

    pub const fn salt_len(self) -> usize {
        self.key_len()
    }

    pub fn ring_alg(self) -> &'static aead::Algorithm {
        match self {
            Self::Aes128Gcm => &aead::AES_128_GCM,
            Self::Aes256Gcm => &aead::AES_256_GCM,
            Self::ChaCha20Poly1305 => &aead::CHACHA20_POLY1305,
        }
    }

    pub fn parse_ss(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "aes-128-gcm" | "2022-blake3-aes-128-gcm" => Some(Self::Aes128Gcm),
            "aes-256-gcm" | "2022-blake3-aes-256-gcm" => Some(Self::Aes256Gcm),
            "chacha20-ietf-poly1305" | "chacha20-poly1305" => Some(Self::ChaCha20Poly1305),
            _ => None,
        }
    }

    pub fn seal_in_place(
        &self,
        key_bytes: &[u8],
        nonce: [u8; 12],
        buf: &mut Vec<u8>,
    ) -> Result<(), Error> {
        let unbound = UnboundKey::new(self.ring_alg(), key_bytes)
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid AEAD key length"))?;
        let key = LessSafeKey::new(unbound);
        key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), buf)
            .map_err(|_| Error::other("AEAD seal failed"))
    }

    pub fn open_in_place<'a>(
        &self,
        key_bytes: &[u8],
        nonce: [u8; 12],
        buf: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        let unbound = UnboundKey::new(self.ring_alg(), key_bytes)
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid AEAD key length"))?;
        let key = LessSafeKey::new(unbound);
        key.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::empty(), buf)
            .map(|slice| &*slice)
            .map_err(|_| Error::new(ErrorKind::InvalidData, "AEAD authentication failed"))
    }
}

/// Increment a 96-bit little-endian AEAD nonce counter.
pub fn increment_nonce_le(nonce: &mut [u8; 12]) {
    for b in nonce.iter_mut() {
        let (next, overflow) = b.overflowing_add(1);
        *b = next;
        if !overflow {
            break;
        }
    }
}

/// Legacy OpenSSL `EVP_BytesToKey` (MD5) password-to-key derivation for Shadowsocks AEAD.
pub fn evp_bytes_to_key(password: &[u8], key_len: usize) -> Vec<u8> {
    let mut key = Vec::with_capacity(key_len + 16);
    let mut prev: Vec<u8> = Vec::new();
    while key.len() < key_len {
        let mut hasher = Md5::new();
        hasher.update(&prev);
        hasher.update(password);
        let digest = hasher.finalize();
        prev = digest.to_vec();
        key.extend_from_slice(&prev);
    }
    key.truncate(key_len);
    key
}

/// HKDF-SHA1 session subkey derivation (`info = b"ss-subkey"`) for Shadowsocks AEAD.
pub fn hkdf_sha1_subkey(master_key: &[u8], salt: &[u8], key_len: usize) -> Result<Vec<u8>, Error> {
    struct Len(usize);
    impl hkdf::KeyType for Len {
        fn len(&self) -> usize {
            self.0
        }
    }
    let s = hkdf::Salt::new(hkdf::HKDF_SHA1_FOR_LEGACY_USE_ONLY, salt);
    let prk = s.extract(master_key);
    let okm = prk
        .expand(&[b"ss-subkey"], Len(key_len))
        .map_err(|_| Error::other("hkdf expand failed"))?;
    let mut out = vec![0u8; key_len];
    okm.fill(&mut out)
        .map_err(|_| Error::other("hkdf fill failed"))?;
    Ok(out)
}

#[derive(Debug)]
enum ReadPhase {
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
    dec_key: LessSafeKey,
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
            dec_key,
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
                                let mut raw = *buf;
                                let plain_len = this
                                    .dec_key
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
                                let mut raw = std::mem::take(buf);
                                let plain_slice = this
                                    .dec_key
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

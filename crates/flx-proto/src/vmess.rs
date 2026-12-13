use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use aes::Aes128;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit, generic_array::GenericArray};
use flx_core::TargetAddr;
use md5::{Digest, Md5};
use ring::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::hmac;

use crate::addr::fill_random;

const VMESS_MAGIC: &[u8] = b"c48619fe-8f02-49e0-b9e9-edf763e17e21";
const KDF_SALT_CONST_AUTH_ID: &[u8] = b"AES Auth ID Encryption";
const KDF_SALT_CONST_HEADER_LEN_KEY: &[u8] = b"VMess Header AEAD Key_Length";
const KDF_SALT_CONST_HEADER_LEN_IV: &[u8] = b"VMess Header AEAD Nonce_Length";
const KDF_SALT_CONST_HEADER_KEY: &[u8] = b"VMess Header AEAD Key";
const KDF_SALT_CONST_HEADER_IV: &[u8] = b"VMess Header AEAD Nonce";
const KDF_SALT_CONST_VMESS_AEAD_KDF: &[u8] = b"VMess AEAD KDF";

/// VMess AEAD request header fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmessRequestHeader {
    pub body_iv: [u8; 16],
    pub body_key: [u8; 16],
    pub resp_auth_v: u8,
    pub options: u8,
    pub security: u8,
    pub command: u8,
    pub target: TargetAddr,
}

/// Derive VMess `cmd_key = MD5(uuid || VMESS_MAGIC)`.
pub fn vmess_cmd_key(uuid: &[u8; 16]) -> [u8; 16] {
    let mut hasher = Md5::new();
    hasher.update(uuid);
    hasher.update(VMESS_MAGIC);
    let digest = hasher.finalize();
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest);
    out
}

/// Recursive HMAC-SHA256 KDF specified by VMess AEAD.
pub fn vmess_kdf(key: &[u8], path: &[&[u8]]) -> [u8; 32] {
    let mut current_key = hmac_sha256(KDF_SALT_CONST_VMESS_AEAD_KDF, key);
    for segment in path {
        current_key = hmac_sha256(&current_key, segment);
    }
    current_key
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let k = hmac::Key::new(hmac::HMAC_SHA256, key);
    let tag = hmac::sign(&k, data);
    let mut out = [0u8; 32];
    out.copy_from_slice(tag.as_ref());
    out
}

/// Standard IEEE 802.3 CRC32 used inside VMess AEAD AuthID.
fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// 32-bit FNV-1a checksum appended to VMess request header plaintext.
fn fnv1a_32(data: &[u8]) -> u32 {
    let mut hash = 0x811C_9DC5u32;
    for &b in data {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Generate a 16-byte AES-128-ECB encrypted VMess AEAD AuthID from `cmd_key` and timestamp.
pub fn create_auth_id(cmd_key: &[u8; 16], timestamp: u64) -> Result<[u8; 16], Error> {
    let mut plain = [0u8; 16];
    plain[..8].copy_from_slice(&timestamp.to_be_bytes());
    fill_random(&mut plain[8..12])?;
    let crc = crc32_ieee(&plain[..12]);
    plain[12..16].copy_from_slice(&crc.to_be_bytes());

    let auth_key_full = vmess_kdf(cmd_key, &[KDF_SALT_CONST_AUTH_ID]);
    let cipher = Aes128::new(GenericArray::from_slice(&auth_key_full[..16]));
    let mut block = GenericArray::clone_from_slice(&plain);
    cipher.encrypt_block(&mut block);
    let mut out = [0u8; 16];
    out.copy_from_slice(&block);
    Ok(out)
}

/// Decrypt and validate a 16-byte VMess AEAD AuthID, returning the embedded timestamp.
pub fn verify_auth_id(cmd_key: &[u8; 16], auth_id: &[u8; 16]) -> Result<u64, Error> {
    let auth_key_full = vmess_kdf(cmd_key, &[KDF_SALT_CONST_AUTH_ID]);
    let cipher = Aes128::new(GenericArray::from_slice(&auth_key_full[..16]));
    let mut block = GenericArray::clone_from_slice(auth_id);
    cipher.decrypt_block(&mut block);
    let expected_crc = crc32_ieee(&block[..12]);
    let got_crc = u32::from_be_bytes([block[12], block[13], block[14], block[15]]);
    if expected_crc != got_crc {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "VMess AuthID CRC mismatch",
        ));
    }
    Ok(u64::from_be_bytes([
        block[0], block[1], block[2], block[3], block[4], block[5], block[6], block[7],
    ]))
}

/// Seal a VMess AEAD wire request (`AuthID(16B) | EncLen(18B) | Nonce(8B) | EncHeader(N+16B)`).
pub fn seal_vmess_aead_request(
    uuid: &[u8; 16],
    timestamp: u64,
    header: &VmessRequestHeader,
) -> Result<Vec<u8>, Error> {
    let cmd_key = vmess_cmd_key(uuid);
    let auth_id = create_auth_id(&cmd_key, timestamp)?;
    let mut conn_nonce = [0u8; 8];
    fill_random(&mut conn_nonce)?;

    let mut plain = Vec::with_capacity(64);
    plain.push(0x01); // version
    plain.extend_from_slice(&header.body_iv);
    plain.extend_from_slice(&header.body_key);
    plain.push(header.resp_auth_v);
    plain.push(header.options);
    let pad_len = 4u8;
    plain.push((pad_len << 4) | (header.security & 0x0f));
    plain.push(0x00); // reserved
    plain.push(header.command);
    plain.extend_from_slice(&header.target.port().to_be_bytes());
    match &header.target {
        TargetAddr::Socket(SocketAddr::V4(v4)) => {
            plain.push(0x01);
            plain.extend_from_slice(&v4.ip().octets());
        }
        TargetAddr::Socket(SocketAddr::V6(v6)) => {
            plain.push(0x03);
            plain.extend_from_slice(&v6.ip().octets());
        }
        TargetAddr::Domain(host, _) => {
            let b = host.as_bytes();
            let len = u8::try_from(b.len())
                .map_err(|_| Error::new(ErrorKind::InvalidInput, "VMess domain > 255"))?;
            plain.push(0x02);
            plain.push(len);
            plain.extend_from_slice(b);
        }
    }
    let pad_start = plain.len();
    plain.resize(pad_start + pad_len as usize, 0);
    fill_random(&mut plain[pad_start..])?;
    let fnv = fnv1a_32(&plain);
    plain.extend_from_slice(&fnv.to_be_bytes());

    let len_key_full = vmess_kdf(
        &cmd_key,
        &[KDF_SALT_CONST_HEADER_LEN_KEY, &auth_id, &conn_nonce],
    );
    let len_iv_full = vmess_kdf(
        &cmd_key,
        &[KDF_SALT_CONST_HEADER_LEN_IV, &auth_id, &conn_nonce],
    );
    let mut len_buf = (plain.len() as u16).to_be_bytes().to_vec();
    aes128_gcm_seal(
        &len_key_full[..16],
        &len_iv_full[..12],
        &auth_id,
        &mut len_buf,
    )?;

    let hdr_key_full = vmess_kdf(
        &cmd_key,
        &[KDF_SALT_CONST_HEADER_KEY, &auth_id, &conn_nonce],
    );
    let hdr_iv_full = vmess_kdf(&cmd_key, &[KDF_SALT_CONST_HEADER_IV, &auth_id, &conn_nonce]);
    aes128_gcm_seal(
        &hdr_key_full[..16],
        &hdr_iv_full[..12],
        &auth_id,
        &mut plain,
    )?;

    let mut out = Vec::with_capacity(16 + len_buf.len() + 8 + plain.len());
    out.extend_from_slice(&auth_id);
    out.extend_from_slice(&len_buf);
    out.extend_from_slice(&conn_nonce);
    out.extend_from_slice(&plain);
    Ok(out)
}

/// Open and validate a VMess AEAD wire request, returning `(timestamp, VmessRequestHeader)`.
pub fn open_vmess_aead_request(
    uuid: &[u8; 16],
    wire: &[u8],
) -> Result<(u64, VmessRequestHeader), Error> {
    if wire.len() < 16 + 18 + 8 + 16 {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated VMess AEAD request",
        ));
    }
    let cmd_key = vmess_cmd_key(uuid);
    let auth_id: [u8; 16] = wire[0..16].try_into().unwrap();
    let timestamp = verify_auth_id(&cmd_key, &auth_id)?;
    let mut enc_len = wire[16..34].to_vec();
    let conn_nonce: [u8; 8] = wire[34..42].try_into().unwrap();

    let len_key_full = vmess_kdf(
        &cmd_key,
        &[KDF_SALT_CONST_HEADER_LEN_KEY, &auth_id, &conn_nonce],
    );
    let len_iv_full = vmess_kdf(
        &cmd_key,
        &[KDF_SALT_CONST_HEADER_LEN_IV, &auth_id, &conn_nonce],
    );
    let plain_len_bytes = aes128_gcm_open(
        &len_key_full[..16],
        &len_iv_full[..12],
        &auth_id,
        &mut enc_len,
    )?;
    let header_len = u16::from_be_bytes([plain_len_bytes[0], plain_len_bytes[1]]) as usize;
    if wire.len() < 42 + header_len + 16 {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated VMess AEAD body",
        ));
    }

    let hdr_key_full = vmess_kdf(
        &cmd_key,
        &[KDF_SALT_CONST_HEADER_KEY, &auth_id, &conn_nonce],
    );
    let hdr_iv_full = vmess_kdf(&cmd_key, &[KDF_SALT_CONST_HEADER_IV, &auth_id, &conn_nonce]);
    let mut enc_hdr = wire[42..42 + header_len + 16].to_vec();
    let plain = aes128_gcm_open(
        &hdr_key_full[..16],
        &hdr_iv_full[..12],
        &auth_id,
        &mut enc_hdr,
    )?;
    if plain.len() < 42 || plain[0] != 0x01 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid VMess request version/len",
        ));
    }
    let body_end = plain.len() - 4;
    if body_end < 41 {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated VMess request header body",
        ));
    }
    let got_fnv = u32::from_be_bytes(plain[body_end..].try_into().unwrap());
    if fnv1a_32(&plain[..body_end]) != got_fnv {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "VMess FNV1a checksum mismatch",
        ));
    }

    let body_iv: [u8; 16] = plain[1..17].try_into().unwrap();
    let body_key: [u8; 16] = plain[17..33].try_into().unwrap();
    let resp_auth_v = plain[33];
    let options = plain[34];
    let security = plain[35] & 0x0f;
    let command = plain[37];
    let port = u16::from_be_bytes([plain[38], plain[39]]);
    let target = match plain[40] {
        0x01 => {
            if body_end < 45 {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated VMess IPv4 address",
                ));
            }
            let ip = Ipv4Addr::new(plain[41], plain[42], plain[43], plain[44]);
            TargetAddr::Socket(SocketAddr::new(IpAddr::V4(ip), port))
        }
        0x02 => {
            if body_end < 42 {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated VMess domain length",
                ));
            }
            let len = plain[41] as usize;
            let domain_end = 42usize.checked_add(len).ok_or_else(|| {
                Error::new(ErrorKind::InvalidData, "VMess domain length overflow")
            })?;
            if domain_end > body_end {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated VMess domain bytes",
                ));
            }
            let host = String::from_utf8(plain[42..domain_end].to_vec())
                .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid VMess utf-8 domain"))?;
            TargetAddr::Domain(host, port)
        }
        0x03 => {
            if body_end < 57 {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated VMess IPv6 address",
                ));
            }
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&plain[41..57]);
            TargetAddr::Socket(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port))
        }
        other => {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("unsupported VMess ATYP 0x{other:02x}"),
            ));
        }
    };

    Ok((
        timestamp,
        VmessRequestHeader {
            body_iv,
            body_key,
            resp_auth_v,
            options,
            security,
            command,
            target,
        },
    ))
}

fn aes128_gcm_seal(key: &[u8], iv: &[u8], aad: &[u8], buf: &mut Vec<u8>) -> Result<(), Error> {
    let k = LessSafeKey::new(
        UnboundKey::new(&AES_128_GCM, key).map_err(|_| Error::other("invalid aes128 key"))?,
    );
    let nonce: [u8; 12] = iv.try_into().map_err(|_| Error::other("invalid iv len"))?;
    k.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad), buf)
        .map_err(|_| Error::other("vmess gcm seal failed"))
}

fn aes128_gcm_open<'a>(
    key: &[u8],
    iv: &[u8],
    aad: &[u8],
    buf: &'a mut [u8],
) -> Result<&'a [u8], Error> {
    let k = LessSafeKey::new(
        UnboundKey::new(&AES_128_GCM, key).map_err(|_| Error::other("invalid aes128 key"))?,
    );
    let nonce: [u8; 12] = iv.try_into().map_err(|_| Error::other("invalid iv len"))?;
    k.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(aad), buf)
        .map(|s| &*s)
        .map_err(|_| Error::new(ErrorKind::InvalidData, "vmess gcm open failed"))
}

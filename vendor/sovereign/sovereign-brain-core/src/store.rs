//! App-independent `~/.config/sovereign/brains.json` persistence and zero-Keychain-prompt
//! authenticated encrypted `vault.enc` (HKDF-SHA256 + SHA256-CTR + HMAC-SHA256).
//!
//! Security invariants:
//! - Production config lives strictly in `~/.config/sovereign/` (independent of any App bundle,
//!   NEVER deleted when a single App is uninstalled, NEVER under `/tmp` or `/private/tmp`).
//! - Tests override the directory via `SOVEREIGN_CONFIG_DIR` so real user state is NEVER polluted.
//! - Every directory is enforced `0700` (rejecting symlinks and `0777`/group-writable parents).
//! - Every file write is atomic (`O_CREAT|O_EXCL` `0600` temp file + `sync_all` + `rename`).
//! - Every file read uses `O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC` + `fstat` (`S_ISREG`,
//!   `uid == geteuid()`, `(mode & 0o7777) == 0o600`, bounded size).
//! - Secrets live ONLY in `vault.enc` (Encrypt-then-MAC bound to `0600` `.device.key`), wrapped
//!   in zeroizing [`SecretString`] whose `Debug`/`Display` ALWAYS print `SecretString([REDACTED])`.

use crate::error::BrainError;
use crate::types::BrainConfig;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sovereign_proto::validate_no_duplicate_keys;
use std::collections::BTreeMap;
use std::env;
#[cfg(unix)]
use std::ffi::CString;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
#[cfg(unix)]
use std::os::unix::io::{AsRawFd, FromRawFd};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{compiler_fence, AtomicU64, Ordering};

/// Maximum size of `brains.json` (512 KiB).
pub const MAX_BRAINS_FILE_BYTES: u64 = 512 * 1024;

/// Maximum size of `vault.enc` (512 KiB).
pub const MAX_VAULT_FILE_BYTES: u64 = 512 * 1024;

/// Maximum size of `.device.key` (256 bytes).
pub const MAX_DEVICE_KEY_BYTES: u64 = 256;

/// Environment variable overriding `~/.config/sovereign` (for isolated tests).
pub const SOVEREIGN_CONFIG_DIR_ENV: &str = "SOVEREIGN_CONFIG_DIR";

/// Magic header for `vault.enc` v1 (`"SVLT"` + version `1`).
pub const VAULT_MAGIC: [u8; 4] = *b"SVLT";
pub const VAULT_VERSION: u8 = 1;
const VAULT_NONCE_LEN: usize = 16;
const VAULT_TAG_LEN: usize = 32;
pub const VAULT_HEADER_LEN: usize = 4 + 1 + VAULT_NONCE_LEN + VAULT_TAG_LEN; // 53 bytes
const DEVICE_KEY_LEN: usize = 32;

/// Zeroizes a mutable byte slice in place using volatile writes and a `SeqCst` compiler fence.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid, aligned, writable `&mut u8`.
        unsafe {
            std::ptr::write_volatile(b as *mut u8, 0u8);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

/// Constant-time byte slice equality check.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff: u8 = u8::from(a.len() != b.len());
    for i in 0..max_len {
        let ba = a.get(i).copied().unwrap_or(0);
        let bb = b.get(i).copied().unwrap_or(0);
        diff |= ba ^ bb;
    }
    std::hint::black_box(diff) == 0
}

/// Zeroizing secret wrapper whose `Debug` and `Display` ALWAYS print `SecretString([REDACTED])`.
pub struct SecretString {
    bytes: Vec<u8>,
}

impl SecretString {
    pub fn new(raw: impl Into<String>) -> Self {
        Self {
            bytes: raw.into().into_bytes(),
        }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes).expect("SecretString always holds valid UTF-8")
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Safe redacted hint showing only the last 4 characters when long enough (`•••• 9k4m`).
    pub fn mask_hint(&self) -> String {
        let chars: Vec<char> = self.as_str().chars().collect();
        if chars.len() >= 8 {
            let tail: String = chars[chars.len() - 4..].iter().collect();
            format!("•••• {tail}")
        } else if !chars.is_empty() {
            "••••".to_string()
        } else {
            String::new()
        }
    }
}

impl Clone for SecretString {
    fn clone(&self) -> Self {
        Self {
            bytes: self.bytes.clone(),
        }
    }
}

impl PartialEq for SecretString {
    fn eq(&self, other: &Self) -> bool {
        constant_time_eq(&self.bytes, &other.bytes)
    }
}

impl Eq for SecretString {}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString([REDACTED])")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString([REDACTED])")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.bytes);
        self.bytes.clear();
    }
}

/// Zeroizing 32-byte symmetric key wrapper whose `Debug` ALWAYS prints `ZeroizingKey([REDACTED])`.
pub struct ZeroizingKey(pub(crate) [u8; 32]);

impl ZeroizingKey {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for ZeroizingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ZeroizingKey([REDACTED])")
    }
}

impl Drop for ZeroizingKey {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.0);
    }
}

/// Built-in lowercase hexadecimal encoder (zero external `hex` crate dependency).
pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(TABLE[(b >> 4) as usize] as char);
        out.push(TABLE[(b & 0x0f) as usize] as char);
    }
    out
}

/// Built-in hexadecimal decoder (case-insensitive, rejects odd length or non-hex bytes).
pub(crate) fn hex_decode(input: &str) -> Result<Vec<u8>, BrainError> {
    let raw = input.as_bytes();
    if !raw.len().is_multiple_of(2) {
        return Err(BrainError::InvalidArgument(
            "hex string must have even length".to_string(),
        ));
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(raw.len() / 2);
    for &[h, l] in raw.as_chunks::<2>().0 {
        let hi = val(h).ok_or_else(|| {
            BrainError::InvalidArgument("invalid hexadecimal character".to_string())
        })?;
        let lo = val(l).ok_or_else(|| {
            BrainError::InvalidArgument("invalid hexadecimal character".to_string())
        })?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

/// Returns current effective Unix UID (returns `0` on non-Unix platforms).
pub fn current_euid() -> u32 {
    #[cfg(unix)]
    {
        // SAFETY: `geteuid` has no preconditions and cannot fail.
        unsafe { libc::geteuid() }
    }
    #[cfg(not(unix))]
    {
        0
    }
}

/// Returns `true` if `path` resides under `/tmp` or `/private/tmp` (checked both lexically and
/// via canonicalized parent to catch symlinks into `/tmp`).
pub fn is_tmp_path(path: &Path) -> bool {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => return true, // Fail closed
        }
    };
    if abs.starts_with("/tmp") || abs.starts_with("/private/tmp") {
        return true;
    }
    if let Some(parent) = abs.parent() {
        if let Ok(canon) = fs::canonicalize(parent) {
            if canon.starts_with("/tmp") || canon.starts_with("/private/tmp") {
                return true;
            }
        }
    }
    false
}

/// Resolves the shared sovereign configuration directory:
/// 1. If `SOVEREIGN_CONFIG_DIR` is set (for tests / custom isolated environments), returns that path.
/// 2. Otherwise returns `$HOME/.config/sovereign`, hard-refusing `/tmp` or `/private/tmp` in production!
pub fn resolve_sovereign_config_dir() -> Result<PathBuf, BrainError> {
    if let Ok(custom) = env::var(SOVEREIGN_CONFIG_DIR_ENV) {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    let home = env::var_os("HOME")
        .or_else(|| {
            #[cfg(windows)]
            {
                env::var_os("USERPROFILE")
            }
            #[cfg(not(windows))]
            {
                None
            }
        })
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| BrainError::InsecurePermissions {
            path: "$HOME/.config/sovereign".to_string(),
            mode: 0,
            owner_uid: 0,
            expected_uid: current_euid(),
        })?;
    let dir = home.join(".config").join("sovereign");
    if is_tmp_path(&dir) {
        return Err(BrainError::InsecurePermissions {
            path: dir.display().to_string(),
            mode: 0,
            owner_uid: 0,
            expected_uid: current_euid(),
        });
    }
    Ok(dir)
}

fn to_absolute_lexical(path: &Path) -> Result<PathBuf, BrainError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(env::current_dir()?.join(path))
    }
}

#[cfg(unix)]
fn validate_dir_component(cur: &Path, euid: u32) -> Result<(), BrainError> {
    let meta = fs::symlink_metadata(cur)?;
    let mode = meta.mode() & 0o7777;
    let owner_uid = meta.uid();

    if meta.file_type().is_symlink() {
        // Allow ONLY canonical macOS root-owned system symlinks (/tmp -> private/tmp, /var -> private/var).
        let is_macos_system_symlink =
            owner_uid == 0 && matches!(cur.to_str(), Some("/tmp" | "/var"));
        if !is_macos_system_symlink {
            return Err(BrainError::InsecurePermissions {
                path: cur.display().to_string(),
                mode,
                owner_uid,
                expected_uid: euid,
            });
        }
        let target = fs::read_link(cur)?;
        let expected_canonical = match cur.to_str() {
            Some("/tmp") if matches!(target.to_str(), Some("private/tmp" | "/private/tmp")) => {
                Path::new("/private/tmp")
            }
            Some("/var") if matches!(target.to_str(), Some("private/var" | "/private/var")) => {
                Path::new("/private/var")
            }
            _ => {
                return Err(BrainError::InsecurePermissions {
                    path: cur.display().to_string(),
                    mode,
                    owner_uid,
                    expected_uid: euid,
                });
            }
        };
        return validate_dir_component(expected_canonical, euid);
    }

    if !meta.file_type().is_dir() {
        return Err(BrainError::InsecurePermissions {
            path: cur.display().to_string(),
            mode,
            owner_uid,
            expected_uid: euid,
        });
    }

    let is_system_sticky_tmp = owner_uid == 0
        && (mode & 0o1000 != 0)
        && matches!(
            cur.to_str(),
            Some("/tmp" | "/private/tmp" | "/var/tmp" | "/private/var/tmp")
        );

    if owner_uid == 0 {
        if (mode & 0o022 != 0) && !is_system_sticky_tmp {
            return Err(BrainError::InsecurePermissions {
                path: cur.display().to_string(),
                mode,
                owner_uid,
                expected_uid: euid,
            });
        }
        Ok(())
    } else if owner_uid == euid {
        if mode & 0o022 != 0 {
            return Err(BrainError::InsecurePermissions {
                path: cur.display().to_string(),
                mode,
                owner_uid,
                expected_uid: euid,
            });
        }
        Ok(())
    } else {
        Err(BrainError::InsecurePermissions {
            path: cur.display().to_string(),
            mode,
            owner_uid,
            expected_uid: euid,
        })
    }
}

#[cfg(not(unix))]
fn validate_dir_component(cur: &Path, euid: u32) -> Result<(), BrainError> {
    let meta = fs::symlink_metadata(cur)?;
    if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
        return Err(BrainError::InsecurePermissions {
            path: cur.display().to_string(),
            mode: 0,
            owner_uid: 0,
            expected_uid: euid,
        });
    }
    Ok(())
}

/// Validates every ancestor directory of `path` up to `/` (rejects user symlinks, `0777`/group-writable
/// parents, and foreign-owned directories).
pub fn validate_secure_parent_dir(path: &Path) -> Result<(), BrainError> {
    let euid = current_euid();
    let abs = to_absolute_lexical(path)?;
    let Some(parent) = abs.parent() else {
        return Err(BrainError::InsecurePermissions {
            path: path.display().to_string(),
            mode: 0,
            owner_uid: 0,
            expected_uid: euid,
        });
    };

    #[cfg(unix)]
    {
        let mut normal_segments = Vec::new();
        for comp in parent.components() {
            match comp {
                Component::RootDir | Component::CurDir => {}
                Component::Normal(seg) => normal_segments.push(seg),
                Component::ParentDir | Component::Prefix(_) => {
                    return Err(BrainError::InsecurePermissions {
                        path: path.display().to_string(),
                        mode: 0,
                        owner_uid: 0,
                        expected_uid: euid,
                    });
                }
            }
        }

        validate_dir_component(Path::new("/"), euid)?;
        let mut cur = PathBuf::from("/");
        for seg in normal_segments {
            cur.push(seg);
            validate_dir_component(&cur, euid)?;
        }
        Ok(())
    }

    #[cfg(not(unix))]
    {
        let mut cur = PathBuf::new();
        for comp in parent.components() {
            match comp {
                Component::ParentDir => {
                    return Err(BrainError::InsecurePermissions {
                        path: path.display().to_string(),
                        mode: 0,
                        owner_uid: 0,
                        expected_uid: euid,
                    });
                }
                Component::CurDir => {}
                Component::Prefix(_) | Component::RootDir => {
                    cur.push(comp.as_os_str());
                }
                Component::Normal(seg) => {
                    cur.push(seg);
                    validate_dir_component(&cur, euid)?;
                }
            }
        }
        Ok(())
    }
}

/// Ensures `dir` exists as a non-symlink `0700` directory owned by current EUID with secure ancestors.
pub fn ensure_dir_0700(dir: &Path) -> Result<(), BrainError> {
    let euid = current_euid();
    let abs_dir = to_absolute_lexical(dir)?;

    #[cfg(unix)]
    {
        let mut normal_segments = Vec::new();
        for comp in abs_dir.components() {
            match comp {
                Component::RootDir | Component::CurDir => {}
                Component::Normal(seg) => normal_segments.push(seg),
                Component::ParentDir | Component::Prefix(_) => {
                    return Err(BrainError::InsecurePermissions {
                        path: dir.display().to_string(),
                        mode: 0,
                        owner_uid: 0,
                        expected_uid: euid,
                    });
                }
            }
        }

        if normal_segments.is_empty() {
            return Err(BrainError::InsecurePermissions {
                path: dir.display().to_string(),
                mode: 0,
                owner_uid: 0,
                expected_uid: euid,
            });
        }

        validate_dir_component(Path::new("/"), euid)?;

        let mut cur = PathBuf::from("/");
        let total = normal_segments.len();
        for (idx, seg) in normal_segments.into_iter().enumerate() {
            cur.push(seg);
            let is_leaf = idx + 1 == total;
            match fs::symlink_metadata(&cur) {
                Ok(meta) => {
                    if is_leaf {
                        let mode = meta.mode() & 0o7777;
                        let owner_uid = meta.uid();
                        if meta.file_type().is_symlink()
                            || !meta.file_type().is_dir()
                            || owner_uid != euid
                            || (mode & 0o022 != 0)
                        {
                            return Err(BrainError::InsecurePermissions {
                                path: cur.display().to_string(),
                                mode,
                                owner_uid,
                                expected_uid: euid,
                            });
                        }
                    } else {
                        validate_dir_component(&cur, euid)?;
                    }
                }
                Err(e) if e.kind() == ErrorKind::NotFound => match fs::create_dir(&cur) {
                    Ok(()) => {
                        fs::set_permissions(&cur, fs::Permissions::from_mode(0o700))?;
                    }
                    Err(create_err) if create_err.kind() == ErrorKind::AlreadyExists => {
                        validate_dir_component(&cur, euid)?;
                    }
                    Err(create_err) => return Err(BrainError::Io(create_err)),
                },
                Err(e) => return Err(BrainError::Io(e)),
            }
        }

        validate_secure_parent_dir(&abs_dir)?;
        let leaf_meta = fs::symlink_metadata(&abs_dir)?;
        let leaf_mode = leaf_meta.mode() & 0o7777;
        if leaf_meta.file_type().is_symlink()
            || !leaf_meta.file_type().is_dir()
            || leaf_meta.uid() != euid
        {
            return Err(BrainError::InsecurePermissions {
                path: abs_dir.display().to_string(),
                mode: leaf_mode,
                owner_uid: leaf_meta.uid(),
                expected_uid: euid,
            });
        }
        fs::set_permissions(&abs_dir, fs::Permissions::from_mode(0o700))?;
        Ok(())
    }

    #[cfg(not(unix))]
    {
        let mut cur = PathBuf::new();
        let mut saw_normal = false;
        for comp in abs_dir.components() {
            match comp {
                Component::ParentDir => {
                    return Err(BrainError::InsecurePermissions {
                        path: dir.display().to_string(),
                        mode: 0,
                        owner_uid: 0,
                        expected_uid: euid,
                    });
                }
                Component::CurDir => {}
                Component::Prefix(_) | Component::RootDir => {
                    cur.push(comp.as_os_str());
                }
                Component::Normal(seg) => {
                    saw_normal = true;
                    cur.push(seg);
                    match fs::symlink_metadata(&cur) {
                        Ok(_) => validate_dir_component(&cur, euid)?,
                        Err(e) if e.kind() == ErrorKind::NotFound => match fs::create_dir(&cur) {
                            Ok(()) => {}
                            Err(create_err) if create_err.kind() == ErrorKind::AlreadyExists => {
                                validate_dir_component(&cur, euid)?;
                            }
                            Err(create_err) => return Err(BrainError::Io(create_err)),
                        },
                        Err(e) => return Err(BrainError::Io(e)),
                    }
                }
            }
        }
        if !saw_normal {
            return Err(BrainError::InsecurePermissions {
                path: dir.display().to_string(),
                mode: 0,
                owner_uid: 0,
                expected_uid: euid,
            });
        }
        validate_dir_component(&abs_dir, euid)?;
        Ok(())
    }
}

/// Opens an existing file atomically with `O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`,
/// verifies `fstat` (`S_ISREG`, `uid == geteuid()`, `(mode & 0o7777) == 0o600`, `size <= max_bytes`),
/// and reads its bounded contents. Returns `Ok(None)` if the file or parent directory does not exist.
#[cfg(unix)]
pub fn read_file_0600(path: &Path, max_bytes: u64) -> Result<Option<Vec<u8>>, BrainError> {
    let expected_uid = current_euid();

    match validate_secure_parent_dir(path) {
        Ok(()) => {}
        Err(BrainError::Io(e)) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }

    let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        BrainError::InvalidArgument(format!("path contains NUL byte: {}", path.display()))
    })?;

    let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
    // SAFETY: `c_path` is valid NUL-terminated; O_RDONLY takes no mode argument.
    let fd = unsafe { libc::open(c_path.as_ptr(), flags) };
    if fd < 0 {
        let err = std::io::Error::last_os_error();
        if err.kind() == ErrorKind::NotFound {
            return Ok(None);
        }
        if matches!(err.raw_os_error(), Some(libc::ELOOP)) {
            return Err(BrainError::InsecurePermissions {
                path: path.display().to_string(),
                mode: 0o777,
                owner_uid: 0,
                expected_uid,
            });
        }
        return Err(BrainError::Io(err));
    }

    // SAFETY: `fd` is freshly opened and exclusively owned here.
    let file = unsafe { File::from_raw_fd(fd) };

    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `file.as_raw_fd()` is valid and `&mut st` is writable aligned memory.
    let rc = unsafe { libc::fstat(file.as_raw_fd(), &mut st) };
    if rc != 0 {
        return Err(BrainError::Io(std::io::Error::last_os_error()));
    }

    let is_reg = (st.st_mode & libc::S_IFMT) == libc::S_IFREG;
    let mode = (st.st_mode as u32) & 0o7777;
    let owner_uid = st.st_uid;
    if !is_reg || owner_uid != expected_uid || mode != 0o600 {
        return Err(BrainError::InsecurePermissions {
            path: path.display().to_string(),
            mode,
            owner_uid,
            expected_uid,
        });
    }

    if st.st_size < 0 || (st.st_size as u64) > max_bytes {
        return Err(BrainError::FileTooLarge {
            path: path.display().to_string(),
            size: st.st_size.max(0) as u64,
            max: max_bytes,
        });
    }

    let mut raw = Vec::with_capacity((st.st_size as usize).min(4096));
    if let Err(e) = file.take(max_bytes + 1).read_to_end(&mut raw) {
        zeroize_bytes(&mut raw);
        return Err(BrainError::Io(e));
    }

    if (raw.len() as u64) > max_bytes {
        let actual = raw.len() as u64;
        zeroize_bytes(&mut raw);
        return Err(BrainError::FileTooLarge {
            path: path.display().to_string(),
            size: actual,
            max: max_bytes,
        });
    }

    Ok(Some(raw))
}

/// Non-Unix bounded file read that rejects symlinks and non-regular files.
#[cfg(not(unix))]
pub fn read_file_0600(path: &Path, max_bytes: u64) -> Result<Option<Vec<u8>>, BrainError> {
    let expected_uid = current_euid();

    match validate_secure_parent_dir(path) {
        Ok(()) => {}
        Err(BrainError::Io(e)) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }

    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(BrainError::Io(e)),
    };

    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(BrainError::InsecurePermissions {
            path: path.display().to_string(),
            mode: 0,
            owner_uid: 0,
            expected_uid,
        });
    }

    if meta.len() > max_bytes {
        return Err(BrainError::FileTooLarge {
            path: path.display().to_string(),
            size: meta.len(),
            max: max_bytes,
        });
    }

    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(BrainError::Io(e)),
    };

    let mut raw = Vec::with_capacity((meta.len() as usize).min(4096));
    if let Err(e) = file.take(max_bytes + 1).read_to_end(&mut raw) {
        zeroize_bytes(&mut raw);
        return Err(BrainError::Io(e));
    }

    if (raw.len() as u64) > max_bytes {
        let actual = raw.len() as u64;
        zeroize_bytes(&mut raw);
        return Err(BrainError::FileTooLarge {
            path: path.display().to_string(),
            size: actual,
            max: max_bytes,
        });
    }

    Ok(Some(raw))
}

/// Atomically writes `bytes` to `path` with strict `0600` file permissions and `0700` parent dir.
pub fn write_atomic_0600(path: &Path, bytes: &[u8]) -> Result<(), BrainError> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

    if let Some(parent) = path.parent() {
        ensure_dir_0700(parent)?;
    }

    // Refuse overwriting a symlink at the target path itself.
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            #[cfg(unix)]
            let (mode, owner_uid) = (meta.mode() & 0o7777, meta.uid());
            #[cfg(not(unix))]
            let (mode, owner_uid) = (0, 0);
            return Err(BrainError::InsecurePermissions {
                path: path.display().to_string(),
                mode,
                owner_uid,
                expected_uid: current_euid(),
            });
        }
    }

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sovereign.tmp");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{pid}.{seq}"));

    let write_res = (|| -> Result<(), BrainError> {
        let mut opts = OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        opts.mode(0o600);
        let mut file = opts.open(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

/// Safely quarantines a corrupted regular `0600` file (NEVER a symlink, directory, or insecure
/// file) by renaming it to `<filename>.corrupt.<epoch_ms>` while preserving `0600` permissions.
///
/// Returns `Ok(Some(backup_path))` when quarantined, or `Ok(None)` if `path` does not exist.
pub fn quarantine_corrupt_file_0600(path: &Path) -> Result<Option<PathBuf>, BrainError> {
    static QUARANTINE_SEQ: AtomicU64 = AtomicU64::new(1);

    let expected_uid = current_euid();
    match validate_secure_parent_dir(path) {
        Ok(()) => {}
        Err(BrainError::Io(e)) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }

    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(BrainError::Io(e)),
    };
    #[cfg(unix)]
    {
        let mode = meta.mode() & 0o7777;
        let owner_uid = meta.uid();
        if meta.file_type().is_symlink()
            || !meta.file_type().is_file()
            || owner_uid != expected_uid
            || mode != 0o600
        {
            return Err(BrainError::InsecurePermissions {
                path: path.display().to_string(),
                mode,
                owner_uid,
                expected_uid,
            });
        }
    }
    #[cfg(not(unix))]
    {
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(BrainError::InsecurePermissions {
                path: path.display().to_string(),
                mode: 0,
                owner_uid: 0,
                expected_uid,
            });
        }
    }

    let orig_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    let ts = crate::types::epoch_now_ms();
    let mut backup_path = path.with_file_name(format!("{orig_name}.corrupt.{ts}"));
    if backup_path.exists() {
        let seq = QUARANTINE_SEQ.fetch_add(1, Ordering::Relaxed);
        backup_path = path.with_file_name(format!("{orig_name}.corrupt.{ts}.{seq}"));
    }

    fs::rename(path, &backup_path)?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&backup_path, fs::Permissions::from_mode(0o600));
    }
    Ok(Some(backup_path))
}

// ============================================================================
// Pure-Rust Authenticated Encryption (HKDF-SHA256 + SHA256-CTR + HMAC-SHA256)
// ============================================================================

/// Fills `buf` strictly from OS CSPRNG (`/dev/urandom` on Unix, `getrandom` on Windows/other).
pub fn fill_csprng(buf: &mut [u8]) -> Result<(), BrainError> {
    #[cfg(unix)]
    {
        let mut urandom = File::open("/dev/urandom")?;
        urandom.read_exact(buf)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        getrandom::fill(buf).map_err(|e| BrainError::Io(std::io::Error::other(e.to_string())))
    }
}

/// Generates a human-readable share code (`SOV-XXXX-XXXX`, 40-bit unbiased OS CSPRNG entropy).
pub fn generate_share_code() -> Result<String, BrainError> {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut raw = [0u8; 8];
    fill_csprng(&mut raw)?;
    let mut chars = [0u8; 8];
    for (i, b) in raw.iter().enumerate() {
        chars[i] = ALPHABET[(b & 0x1f) as usize];
    }
    let p1 = std::str::from_utf8(&chars[0..4]).unwrap_or("AAAA");
    let p2 = std::str::from_utf8(&chars[4..8]).unwrap_or("BBBB");
    Ok(format!("SOV-{p1}-{p2}"))
}

/// Generates an unpredictable capability lease ID (`lease-<16 hex chars>`, 64-bit OS CSPRNG).
pub fn generate_lease_id() -> Result<String, BrainError> {
    let mut raw = [0u8; 8];
    fill_csprng(&mut raw)?;
    Ok(format!("lease-{}", hex_encode(&raw)))
}

/// RFC 2104 HMAC-SHA256 implemented purely over `sha2::Sha256`.
pub(crate) fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK_LEN: usize = 64;
    let mut k_block = [0u8; BLOCK_LEN];
    if key.len() > BLOCK_LEN {
        let digest = Sha256::digest(key);
        k_block[..32].copy_from_slice(&digest);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_LEN];
    let mut opad = [0x5cu8; BLOCK_LEN];
    for i in 0..BLOCK_LEN {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let outer_hash = outer.finalize();

    zeroize_bytes(&mut k_block);
    zeroize_bytes(&mut ipad);
    zeroize_bytes(&mut opad);

    let mut out = [0u8; 32];
    out.copy_from_slice(&outer_hash);
    out
}

/// RFC 5869 HKDF-SHA256 deriving a single 32-byte key from `(ikm, salt, info)`.
pub(crate) fn hkdf_sha256_32(ikm: &[u8], salt: &[u8], info: &[u8]) -> ZeroizingKey {
    let mut prk = hmac_sha256(salt, ikm);
    let mut expand_input = Vec::with_capacity(info.len() + 1);
    expand_input.extend_from_slice(info);
    expand_input.push(1u8);
    let okm = hmac_sha256(&prk, &expand_input);
    zeroize_bytes(&mut prk);
    zeroize_bytes(&mut expand_input);
    ZeroizingKey(okm)
}

/// SHA256-CTR stream XOR (symmetric encrypt/decrypt).
fn sha256_ctr_xor(enc_key: &[u8; 32], nonce: &[u8; VAULT_NONCE_LEN], data: &mut [u8]) {
    let mut counter: u64 = 0;
    for chunk in data.chunks_mut(32) {
        let mut h = Sha256::new();
        h.update(enc_key);
        h.update(nonce);
        h.update(counter.to_be_bytes());
        let mut ks = h.finalize();
        for (b, k) in chunk.iter_mut().zip(ks.iter()) {
            *b ^= *k;
        }
        zeroize_bytes(&mut ks);
        counter = counter.wrapping_add(1);
    }
}

fn compute_vault_tag(
    mac_key: &[u8; 32],
    nonce: &[u8; VAULT_NONCE_LEN],
    ciphertext: &[u8],
) -> [u8; 32] {
    let mut mac_input = Vec::with_capacity(4 + 1 + VAULT_NONCE_LEN + 8 + ciphertext.len());
    mac_input.extend_from_slice(&VAULT_MAGIC);
    mac_input.push(VAULT_VERSION);
    mac_input.extend_from_slice(nonce);
    mac_input.extend_from_slice(&(ciphertext.len() as u64).to_be_bytes());
    mac_input.extend_from_slice(ciphertext);
    hmac_sha256(mac_key, &mac_input)
}

/// Encrypts `plaintext` with Encrypt-then-MAC (HKDF-SHA256 + SHA256-CTR + HMAC-SHA256).
pub(crate) fn encrypt_vault_blob(
    device_key: &[u8; 32],
    plaintext: &[u8],
) -> Result<Vec<u8>, BrainError> {
    let mut nonce = [0u8; VAULT_NONCE_LEN];
    fill_csprng(&mut nonce)?;

    let enc_key = hkdf_sha256_32(device_key, &nonce, b"sovereign.vault.v1.enc");
    let mac_key = hkdf_sha256_32(device_key, &nonce, b"sovereign.vault.v1.mac");

    let mut ciphertext = plaintext.to_vec();
    sha256_ctr_xor(&enc_key.0, &nonce, &mut ciphertext);
    let tag = compute_vault_tag(&mac_key.0, &nonce, &ciphertext);

    let mut blob = Vec::with_capacity(VAULT_HEADER_LEN + ciphertext.len());
    blob.extend_from_slice(&VAULT_MAGIC);
    blob.push(VAULT_VERSION);
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&tag);
    blob.extend_from_slice(&ciphertext);
    Ok(blob)
}

/// Verifies HMAC-SHA256 tag in constant time BEFORE decrypting `blob`.
pub(crate) fn decrypt_vault_blob(
    device_key: &[u8; 32],
    blob: &[u8],
) -> Result<Vec<u8>, BrainError> {
    if blob.len() < VAULT_HEADER_LEN {
        return Err(BrainError::VaultTampered {
            reason: format!(
                "vault blob truncated ({} < {VAULT_HEADER_LEN} bytes)",
                blob.len()
            ),
        });
    }
    if blob[0..4] != VAULT_MAGIC {
        return Err(BrainError::VaultTampered {
            reason: "invalid vault magic header".to_string(),
        });
    }
    if blob[4] != VAULT_VERSION {
        return Err(BrainError::VaultTampered {
            reason: format!("unsupported vault version {}", blob[4]),
        });
    }

    let mut nonce = [0u8; VAULT_NONCE_LEN];
    nonce.copy_from_slice(&blob[5..5 + VAULT_NONCE_LEN]);
    let stored_tag = &blob[5 + VAULT_NONCE_LEN..VAULT_HEADER_LEN];
    let ciphertext = &blob[VAULT_HEADER_LEN..];

    let enc_key = hkdf_sha256_32(device_key, &nonce, b"sovereign.vault.v1.enc");
    let mac_key = hkdf_sha256_32(device_key, &nonce, b"sovereign.vault.v1.mac");

    let expected_tag = compute_vault_tag(&mac_key.0, &nonce, ciphertext);
    if !constant_time_eq(stored_tag, &expected_tag) {
        return Err(BrainError::VaultTampered {
            reason: "HMAC-SHA256 authentication tag mismatch".to_string(),
        });
    }

    let mut plaintext = ciphertext.to_vec();
    sha256_ctr_xor(&enc_key.0, &nonce, &mut plaintext);
    Ok(plaintext)
}

// ============================================================================
// SecretVault Trait & FileVault (`vault.enc` + `.device.key`)
// ============================================================================

/// Pluggable secret storage seam:
/// - Dev / unsigned builds use [`FileVault`] (`~/.config/sovereign/vault.enc`, zero macOS Keychain popups).
/// - Notarized builds can plug in macOS Keychain Access Group `com.sovereign.shared` implementing this trait.
pub trait SecretVault: Send + Sync {
    fn get(&self, key_ref: &str) -> Result<Option<SecretString>, BrainError>;
    fn set(&self, key_ref: &str, secret: &SecretString) -> Result<(), BrainError>;
    fn delete(&self, key_ref: &str) -> Result<bool, BrainError>;
    fn list_refs(&self) -> Result<Vec<String>, BrainError>;
    fn backend_name(&self) -> &'static str;
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct VaultPlaintextDoc {
    schema: String,
    secrets: BTreeMap<String, String>,
}

/// Device-bound `0600` authenticated encrypted file vault (`vault.enc` + `.device.key`).
#[derive(Debug, Clone)]
pub struct FileVault {
    vault_path: PathBuf,
    device_key_path: PathBuf,
}

impl FileVault {
    pub fn in_dir(config_dir: &Path) -> Self {
        Self {
            vault_path: config_dir.join("vault.enc"),
            device_key_path: config_dir.join(".device.key"),
        }
    }

    pub fn vault_path(&self) -> &Path {
        &self.vault_path
    }

    pub fn device_key_path(&self) -> &Path {
        &self.device_key_path
    }

    /// Derives a domain-separated 32-byte RAII [`ZeroizingKey`] from `.device.key` without
    /// exposing raw key bytes or leaving naked `[u8; 32]` copies on the stack.
    pub fn derive_domain_key(
        &self,
        domain: &[u8],
        create_if_missing: bool,
    ) -> Result<Option<ZeroizingKey>, BrainError> {
        let Some(key) = self.load_or_create_device_key(create_if_missing)? else {
            return Ok(None);
        };
        Ok(Some(hkdf_sha256_32(
            key.as_bytes(),
            b"sovereign.domain.v1",
            domain,
        )))
    }

    fn load_or_create_device_key(
        &self,
        create_if_missing: bool,
    ) -> Result<Option<ZeroizingKey>, BrainError> {
        if let Some(mut raw) = read_file_0600(&self.device_key_path, MAX_DEVICE_KEY_BYTES)? {
            let parsed = (|| -> Result<ZeroizingKey, BrainError> {
                let text = std::str::from_utf8(&raw).map_err(|_| BrainError::VaultTampered {
                    reason: "device key file is not valid UTF-8 hex".to_string(),
                })?;
                let mut decoded =
                    hex_decode(text.trim()).map_err(|_| BrainError::VaultTampered {
                        reason: "device key file is not valid hex".to_string(),
                    })?;
                if decoded.len() != DEVICE_KEY_LEN {
                    zeroize_bytes(&mut decoded);
                    return Err(BrainError::VaultTampered {
                        reason: format!("device key has invalid length {}", decoded.len()),
                    });
                }
                let mut key = [0u8; DEVICE_KEY_LEN];
                key.copy_from_slice(&decoded);
                zeroize_bytes(&mut decoded);
                Ok(ZeroizingKey(key))
            })();
            zeroize_bytes(&mut raw);
            return parsed.map(Some);
        }

        if !create_if_missing {
            return Ok(None);
        }

        let mut raw_key = [0u8; DEVICE_KEY_LEN];
        fill_csprng(&mut raw_key)?;
        let mut hex_line = hex_encode(&raw_key);
        hex_line.push('\n');
        let mut hex_bytes = hex_line.into_bytes();
        let write_res = write_atomic_0600(&self.device_key_path, &hex_bytes);
        zeroize_bytes(&mut hex_bytes);
        if let Err(e) = write_res {
            zeroize_bytes(&mut raw_key);
            return Err(e);
        }
        Ok(Some(ZeroizingKey(raw_key)))
    }

    fn load_map(&self) -> Result<BTreeMap<String, SecretString>, BrainError> {
        let Some(blob) = read_file_0600(&self.vault_path, MAX_VAULT_FILE_BYTES)? else {
            return Ok(BTreeMap::new());
        };
        let key =
            self.load_or_create_device_key(false)?
                .ok_or_else(|| BrainError::VaultTampered {
                    reason: "vault.enc exists but .device.key is missing".to_string(),
                })?;
        let mut plaintext = decrypt_vault_blob(&key.0, &blob)?;
        let res = (|| -> Result<BTreeMap<String, SecretString>, BrainError> {
            let text = std::str::from_utf8(&plaintext).map_err(|_| BrainError::VaultTampered {
                reason: "decrypted vault payload is not valid UTF-8".to_string(),
            })?;
            validate_no_duplicate_keys(text)?;
            let doc: VaultPlaintextDoc =
                serde_json::from_value(serde_json::from_str::<serde_json::Value>(text)?)?;
            if doc.schema != "sovereign.vault.v1" {
                return Err(BrainError::VaultTampered {
                    reason: format!("unexpected vault schema {:?}", doc.schema),
                });
            }
            let mut out = BTreeMap::new();
            for (k, v) in doc.secrets {
                out.insert(k, SecretString::new(v));
            }
            Ok(out)
        })();
        zeroize_bytes(&mut plaintext);
        res
    }

    fn save_map(&self, secrets: &BTreeMap<String, SecretString>) -> Result<(), BrainError> {
        let key = self
            .load_or_create_device_key(true)?
            .expect("create_if_missing=true always yields key");
        let mut plain_map = BTreeMap::new();
        for (k, v) in secrets {
            plain_map.insert(k.clone(), v.as_str().to_string());
        }
        let doc = VaultPlaintextDoc {
            schema: "sovereign.vault.v1".to_string(),
            secrets: plain_map,
        };
        let doc_val = serde_json::to_value(&doc)?;
        let mut serialized = serde_json::to_string(&doc_val)?.into_bytes();
        let blob_res = encrypt_vault_blob(&key.0, &serialized);
        zeroize_bytes(&mut serialized);
        let blob = blob_res?;
        write_atomic_0600(&self.vault_path, &blob)
    }
}

impl SecretVault for FileVault {
    fn get(&self, key_ref: &str) -> Result<Option<SecretString>, BrainError> {
        let trimmed = key_ref.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let map = self.load_map()?;
        Ok(map.get(trimmed).cloned())
    }

    fn set(&self, key_ref: &str, secret: &SecretString) -> Result<(), BrainError> {
        let trimmed = key_ref.trim();
        if trimmed.is_empty() {
            return Err(BrainError::InvalidArgument(
                "vault key_ref cannot be empty".to_string(),
            ));
        }
        let mut map = self.load_map()?;
        map.insert(trimmed.to_string(), secret.clone());
        self.save_map(&map)
    }

    fn delete(&self, key_ref: &str) -> Result<bool, BrainError> {
        let trimmed = key_ref.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let mut map = self.load_map()?;
        let existed = map.remove(trimmed).is_some();
        if existed {
            self.save_map(&map)?;
        }
        Ok(existed)
    }

    fn list_refs(&self) -> Result<Vec<String>, BrainError> {
        let map = self.load_map()?;
        Ok(map.keys().cloned().collect())
    }

    fn backend_name(&self) -> &'static str {
        "file_vault_enc_v1"
    }
}

// ============================================================================
// BrainStore (`~/.config/sovereign/brains.json` + `vault.enc` + `usage.json`)
// ============================================================================

/// App-independent shared store for `sovereign.brain.v1` across all 6 sovereign apps.
#[derive(Debug, Clone)]
pub struct BrainStore {
    config_dir: PathBuf,
    brains_path: PathBuf,
    usage_path: PathBuf,
    vault: FileVault,
}

impl BrainStore {
    /// Opens the shared store at `~/.config/sovereign/` (or `$SOVEREIGN_CONFIG_DIR`).
    pub fn open_default() -> Result<Self, BrainError> {
        let dir = resolve_sovereign_config_dir()?;
        Ok(Self::open_dir(dir))
    }

    /// Opens the shared store at an explicit directory.
    pub fn open_dir(config_dir: PathBuf) -> Self {
        let brains_path = config_dir.join("brains.json");
        let usage_path = config_dir.join("usage.json");
        let vault = FileVault::in_dir(&config_dir);
        Self {
            config_dir,
            brains_path,
            usage_path,
            vault,
        }
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn brains_path(&self) -> &Path {
        &self.brains_path
    }

    pub fn usage_path(&self) -> &Path {
        &self.usage_path
    }

    pub fn vault(&self) -> &FileVault {
        &self.vault
    }

    /// Loads `brains.json` with strict `0600` + `O_NOFOLLOW|O_NONBLOCK` + duplicate-key checks.
    ///
    /// **0-Key Cold Start**: if `brains.json` does not exist yet, returns an empty valid
    /// `sovereign.brain.v1` config immediately without blocking behind any login wall!
    ///
    /// **Self-Recovery**: if an existing `0600` `brains.json` is truncated or contains invalid
    /// JSON/UTF-8, safely quarantines it to `brains.json.corrupt.<epoch_ms>` (`0600`) and
    /// recovers cleanly with `BrainConfig::empty_cold_start()`.
    pub fn load_config(&self) -> Result<BrainConfig, BrainError> {
        let Some(raw) = read_file_0600(&self.brains_path, MAX_BRAINS_FILE_BYTES)? else {
            return Ok(BrainConfig::empty_cold_start());
        };
        let parsed = (|| -> Result<BrainConfig, BrainError> {
            let text = std::str::from_utf8(&raw).map_err(|_| {
                BrainError::InvalidArgument(format!(
                    "{} is not valid UTF-8",
                    self.brains_path.display()
                ))
            })?;
            validate_no_duplicate_keys(text)?;
            let mut cfg: BrainConfig =
                serde_json::from_value(serde_json::from_str::<serde_json::Value>(text)?)?;
            cfg.reconcile();
            cfg.validate()?;
            Ok(cfg)
        })();
        match parsed {
            Ok(cfg) => Ok(cfg),
            Err(_) => {
                let _ = quarantine_corrupt_file_0600(&self.brains_path);
                Ok(BrainConfig::empty_cold_start())
            }
        }
    }

    /// Validates and atomically persists `brains.json` with `0600` perms (`0700` dir).
    pub fn save_config(&self, config: &BrainConfig) -> Result<(), BrainError> {
        config.validate()?;
        let val = serde_json::to_value(config)?;
        let mut serialized = serde_json::to_string_pretty(&val)?;
        serialized.push('\n');
        write_atomic_0600(&self.brains_path, serialized.as_bytes())
    }

    pub fn get_secret(&self, key_ref: &str) -> Result<Option<SecretString>, BrainError> {
        self.vault.get(key_ref)
    }

    pub fn set_secret(&self, key_ref: &str, secret: &SecretString) -> Result<(), BrainError> {
        self.vault.set(key_ref, secret)
    }

    pub fn delete_secret(&self, key_ref: &str) -> Result<bool, BrainError> {
        self.vault.delete(key_ref)
    }

    /// Returns a safe redacted key hint (`•••• 9k4m`) for `key_ref` without exposing the secret.
    pub fn key_hint(&self, key_ref: &str) -> Option<String> {
        self.vault
            .get(key_ref)
            .ok()
            .flatten()
            .map(|s| s.mask_hint())
            .filter(|h| !h.is_empty())
    }
}
